//! A table tab: toolbar (insert, refresh with auto-refresh, filter, export, delete / copy for
//! selected rows, column visibility, paging) and the data grid (port of `TableTabView.tsx`, `DataGrid.tsx`, `GridHeader.tsx`,
//! `GridRow.tsx`, `GridCell.tsx`, `useTableData.ts`).

use dbplus_core::models::ColumnSchema;
use dbplus_core::ops::filter::FilterGroup;
use dbplus_core::services::filter_sql::SortState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::changes::{Change, ChangeSet, RowMark};
use super::column_picker::{ColumnPicker, HiddenColumnsChanged};
use super::grid::data_text::{self, Format};
use super::grid::view::{DataGrid, GridEvent, Marks};
use super::session::WorkspaceSession;
use super::table_settings::{self, TableSettings, POLL_CHOICES};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::buttons::icon_button;
use crate::ui::icon_names::AppIcon;
use crate::ui::refresh_spin::RefreshSpin;
use crate::ui::{icon, r};

const PAGE_SIZES: [i64; 4] = [200, 500, 1000, 5000];

pub enum TableViewEvent {
    /// Toolbar actions that belong to the editing workflow (phase 6) or file export (phase 8).
    InsertRow,
    DeleteRows(Vec<usize>),
    /// A cell was edited in the grid (`None` = NULL); the workspace queues or applies it.
    EditCell {
        row: usize,
        column: String,
        value: Option<String>,
    },
    RestoreRow(usize),
    OpenFilter,
    /// The checked rows changed (edit pane).
    SelectionChanged,
    /// The set of pending changes changed (navbar badge, changelog panel).
    ChangesChanged,
    /// A finished export, ready to be written to the export directory.
    ExportReady {
        extension: &'static str,
        text: String,
        rows: usize,
    },
    ExportFailed(String),
    /// A query was run for the activity log.
    Logged {
        query: String,
        ok: bool,
        error: Option<String>,
        rows: usize,
    },
}

impl EventEmitter<TableViewEvent> for TableView {}

pub struct TableView {
    session: Entity<WorkspaceSession>,
    table: String,
    grid: Entity<DataGrid>,
    loading: bool,
    error: Option<String>,
    page: i64,
    page_size: i64,
    total: i64,
    sort: Option<(String, bool)>,
    has_columns: bool,
    has_rows: bool,
    schema: Vec<ColumnSchema>,
    filters: FilterGroup,
    spin: RefreshSpin,
    page_menu: Entity<MenuButton>,
    copy_menu: Entity<MenuButton>,
    export_menu: Entity<MenuButton>,
    poll_menu: Entity<MenuButton>,
    columns_picker: Entity<ColumnPicker>,
    /// Where this table's hidden columns and auto-refresh are saved.
    settings_key: String,
    poll: Option<u64>,
    poll_task: Option<Task<()>>,
    exporting: bool,
    sequence: u64,
    /// The page as loaded and the edits waiting to be applied on top of it.
    loaded_columns: Vec<String>,
    loaded_rows: Vec<Vec<String>>,
    changes: ChangeSet,
}

pub(crate) fn text_button(
    t: &crate::theme::Tokens,
    id: &'static str,
) -> crate::ui::hover_fade::Fade {
    use crate::ui::hover_fade::HoverFadeExt as _;
    let hover = hsla(t.accent_primary.mix(55.0, t.border_color));
    div()
        .id(id)
        .relative()
        .h(r(28.0))
        .px(r(10.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(r(6.0))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(t.border_color))
        .bg(hsla(t.bg_primary))
        .text_color(hsla(t.text_primary))
        .text_size(r(12.8))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer()
        // TR-03 / TR-05: border colour 0.15 s.
        .hover_fade(
            std::time::Duration::from_millis(150),
            crate::ui::easing::ease,
            move |h, d| crate::ui::hover_fade::border_towards(d, hover, h),
        )
}

impl TableView {
    pub fn new(
        session: Entity<WorkspaceSession>,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let row_limit = session.read(cx).connection().query_row_limit.max(1) as i64;
        let page_size = row_limit.min(200);
        let page_menu = cx.new(|cx| {
            MenuButton::new("page-size", |_| div().into_any_element(), vec![], cx)
                .align(Align::Right)
                .hide_chevron()
        });
        let copy_menu = cx.new(|cx| {
            MenuButton::new("copy-menu", |_| div().into_any_element(), vec![], cx).hide_chevron()
        });
        let export_menu = cx.new(|cx| {
            MenuButton::new("export-menu", |_| div().into_any_element(), vec![], cx).hide_chevron()
        });
        let poll_menu = cx.new(|cx| {
            MenuButton::new("poll-menu", |_| div().into_any_element(), vec![], cx).hide_chevron()
        });
        let columns_picker = cx.new(|cx| ColumnPicker::new(window, cx));
        cx.subscribe(
            &columns_picker,
            |this: &mut Self, _, HiddenColumnsChanged(hidden), cx| {
                let hidden = hidden.clone();
                this.grid
                    .update(cx, |g, cx| g.set_hidden_columns(hidden, cx));
                this.save_settings(cx);
                cx.notify();
            },
        )
        .detach();
        let settings_key = {
            let c = session.read(cx).connection();
            let database = c
                .database_name
                .clone()
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| c.name.clone());
            table_settings::key(c.id, &database, &table)
        };
        let saved = cx.global::<Services>().table_settings.get(&settings_key);
        let grid = cx.new(DataGrid::new);
        cx.subscribe(
            &grid,
            |this: &mut Self, _, event: &GridEvent, cx| match event {
                GridEvent::Sort(column) => this.sort_by(column, cx),
                GridEvent::Checked => {
                    this.rebuild_export_menu(cx);
                    cx.emit(TableViewEvent::SelectionChanged);
                    cx.notify();
                }
                GridEvent::Edit { row, column, value } => cx.emit(TableViewEvent::EditCell {
                    row: *row,
                    column: column.clone(),
                    value: value.clone(),
                }),
                GridEvent::DeleteRow(row) => cx.emit(TableViewEvent::DeleteRows(vec![*row])),
                GridEvent::RestoreRow(row) => cx.emit(TableViewEvent::RestoreRow(*row)),
            },
        )
        .detach();
        let mut view = Self {
            session,
            table,
            grid,
            loading: false,
            error: None,
            page: 1,
            page_size,
            total: 0,
            sort: None,
            has_columns: false,
            has_rows: false,
            schema: Vec::new(),
            filters: dbplus_core::features::filter_model::empty_filter_group(),
            spin: RefreshSpin::default(),
            page_menu,
            copy_menu,
            export_menu,
            poll_menu,
            columns_picker,
            settings_key,
            poll: None,
            poll_task: None,
            exporting: false,
            sequence: 0,
            loaded_columns: Vec::new(),
            loaded_rows: Vec::new(),
            changes: ChangeSet::default(),
        };
        view.grid.update(cx, |g, _| g.set_editable(true));
        let hidden = saved.hidden_columns.clone();
        view.grid
            .update(cx, |g, cx| g.set_hidden_columns(hidden.clone(), cx));
        view.columns_picker
            .update(cx, |p, cx| p.set_hidden(hidden, cx));
        view.poll = saved.poll_seconds.filter(|s| POLL_CHOICES.contains(s));
        view.start_polling(cx);
        view.rebuild_menus(window, cx);
        view.reload(cx);
        view
    }

    // ----- saved view settings -----

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let settings = TableSettings {
            hidden_columns: self.grid.read(cx).hidden_columns().to_vec(),
            poll_seconds: self.poll,
        };
        let key = self.settings_key.clone();
        cx.global_mut::<Services>()
            .table_settings
            .set(&key, settings);
    }

    pub fn hidden_columns(&self, cx: &App) -> Vec<String> {
        self.grid.read(cx).hidden_columns().to_vec()
    }

    pub fn set_hidden_columns(&mut self, hidden: Vec<String>, cx: &mut Context<Self>) {
        self.columns_picker
            .update(cx, |p, cx| p.set_hidden(hidden.clone(), cx));
        self.grid
            .update(cx, |g, cx| g.set_hidden_columns(hidden, cx));
        self.save_settings(cx);
        cx.notify();
    }

    pub fn poll_menu(&self) -> &Entity<MenuButton> {
        &self.poll_menu
    }

    pub fn columns_picker(&self) -> &Entity<ColumnPicker> {
        &self.columns_picker
    }

    // ----- auto refresh -----

    pub fn poll_seconds(&self) -> Option<u64> {
        self.poll
    }

    /// Reloads the table every `seconds` (None turns it off) and remembers the choice.
    pub fn set_poll(&mut self, seconds: Option<u64>, cx: &mut Context<Self>) {
        self.poll = seconds;
        self.start_polling(cx);
        self.save_settings(cx);
        self.rebuild_poll_menu(cx);
        cx.notify();
    }

    fn start_polling(&mut self, cx: &mut Context<Self>) {
        // Dropping the old task stops its loop.
        self.poll_task = self.poll.map(|seconds| {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(seconds))
                    .await;
                if this.update(cx, |this, cx| this.poll_tick(cx)).is_err() {
                    break;
                }
            })
        });
    }

    /// One automatic refresh, skipped while it could disturb the user: a load or export in
    /// flight, pending edits (their row indexes refer to the loaded page) or an open cell editor.
    pub fn poll_tick(&mut self, cx: &mut Context<Self>) {
        if self.loading
            || self.exporting
            || !self.changes.is_empty()
            || self.grid.read(cx).is_editing()
        {
            return;
        }
        self.load(true, cx);
    }

    pub fn table(&self) -> &str {
        &self.table
    }

    pub fn page(&self) -> i64 {
        self.page
    }

    pub fn total(&self) -> i64 {
        self.total
    }

    pub fn columns(&self, cx: &App) -> Vec<String> {
        self.grid.read(cx).columns().to_vec()
    }

    pub fn rows(&self, cx: &App) -> Vec<Vec<String>> {
        self.grid.read(cx).rows().to_vec()
    }

    pub fn grid(&self) -> &Entity<DataGrid> {
        &self.grid
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn page_size(&self) -> i64 {
        self.page_size
    }

    pub fn checked_rows(&self, cx: &App) -> Vec<usize> {
        self.grid.read(cx).checked_rows()
    }

    pub fn set_filters(&mut self, filters: FilterGroup, cx: &mut Context<Self>) {
        self.filters = filters;
        self.page = 1;
        self.reload(cx);
    }

    pub fn filters(&self) -> &FilterGroup {
        &self.filters
    }

    pub fn filter_count(&self) -> usize {
        dbplus_core::features::filter_model::count_enabled_conditions(&self.filters)
    }

    /// Fetches the current page. A newer request supersedes one still in flight.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(false, cx);
    }

    /// `automatic` reloads (auto-refresh) keep the selection and stay out of the activity log.
    fn load(&mut self, automatic: bool, cx: &mut Context<Self>) {
        let Some(session_id) = self.session.read(cx).session_id().map(str::to_string) else {
            return;
        };
        self.loading = true;
        self.error = None;
        self.sequence += 1;
        let sequence = self.sequence;
        self.spin.set_spinning(true, std::time::Instant::now());
        let backend = cx.global::<Services>().backend.clone();
        let (table, page, size, filters) = (
            self.table.clone(),
            self.page,
            self.page_size,
            self.filters.clone(),
        );
        let sort = self.sort.as_ref().map(|(column, asc)| SortState {
            column: column.clone(),
            direction: if *asc { "ASC" } else { "DESC" }.into(),
        });
        let data = backend.call({
            let (session_id, table) = (session_id.clone(), table.clone());
            move |s| async move {
                dbplus_core::ops::db_ops::get_table_data(
                    &s,
                    session_id,
                    table,
                    page as i32,
                    size as i32,
                    filters,
                    sort,
                )
                .await
            }
        });
        let schema = (self.schema.is_empty()).then(|| {
            let table = table.clone();
            backend.call(move |s| async move {
                dbplus_core::ops::db_ops::get_table_schema(&s, session_id, table).await
            })
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = data.await;
            let schema = match schema {
                Some(task) => task.await.ok(),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                if this.sequence != sequence {
                    return;
                }
                this.loading = false;
                this.spin.set_spinning(false, std::time::Instant::now());
                if let Some(schema) = schema {
                    this.schema = schema;
                }
                let query = format!("SELECT * FROM {}", this.table);
                match result {
                    Ok(response) => {
                        let mut columns = response.data.columns;
                        if columns.is_empty() {
                            columns = this.schema.iter().map(|c| c.name.clone()).collect();
                        }
                        this.total = response.total_count;
                        let count = response.data.rows.len();
                        let primary: Vec<String> = this
                            .schema
                            .iter()
                            .filter(|c| c.is_primary_key)
                            .map(|c| c.name.clone())
                            .collect();
                        let foreign: Vec<String> = this
                            .schema
                            .iter()
                            .filter(|c| c.foreign_key.is_some())
                            .map(|c| c.name.clone())
                            .collect();
                        let rows = response.data.rows;
                        this.has_columns = !columns.is_empty();
                        this.has_rows = !rows.is_empty();
                        this.loaded_columns = columns.clone();
                        this.loaded_rows = rows.clone();
                        this.columns_picker
                            .update(cx, |p, cx| p.set_columns(columns.clone(), cx));
                        this.grid.update(cx, |g, cx| {
                            g.set_data(columns, rows, &primary, &foreign, automatic, cx)
                        });
                        this.refresh_display(cx);
                        if !automatic {
                            cx.emit(TableViewEvent::Logged {
                                query,
                                ok: true,
                                error: None,
                                rows: count,
                            });
                        }
                    }
                    Err(error) => {
                        this.error = Some(error.clone());
                        if !automatic {
                            cx.emit(TableViewEvent::Logged {
                                query,
                                ok: false,
                                error: Some(error),
                                rows: 0,
                            });
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ----- pending changes -----

    pub fn changes(&self) -> &ChangeSet {
        &self.changes
    }

    pub fn schema(&self) -> &[ColumnSchema] {
        &self.schema
    }

    pub fn loaded_columns(&self) -> &[String] {
        &self.loaded_columns
    }

    pub fn loaded_rows(&self) -> &[Vec<String>] {
        &self.loaded_rows
    }

    /// Shows the loaded page with the pending edits applied and highlighted.
    fn refresh_display(&mut self, cx: &mut Context<Self>) {
        let loaded = self.loaded_rows.len();
        let mut rows = self.loaded_rows.clone();
        let mut marks = Marks::default();
        for change in self.changes.changes() {
            match change {
                Change::Update { row, column, .. } => {
                    if let Some(col) = self.loaded_columns.iter().position(|c| c == column) {
                        if let Some(value) = self.changes.cell(&self.loaded_rows, *row, col, column)
                        {
                            if let Some(cell) = rows.get_mut(*row).and_then(|r| r.get_mut(col)) {
                                *cell = value.to_string();
                            }
                        }
                        marks.updated.insert((*row, col));
                    }
                }
                Change::Delete { row, .. } => {
                    marks.rows.insert(*row, RowMark::Deleted);
                }
                Change::Insert { values } => {
                    marks.rows.insert(rows.len(), RowMark::Inserted);
                    rows.push(values.clone());
                }
            }
        }
        debug_assert_eq!(rows.len(), self.changes.display_rows(loaded));
        self.grid.update(cx, |g, cx| g.set_display(rows, marks, cx));
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_display(cx);
        cx.emit(TableViewEvent::ChangesChanged);
    }

    pub fn queue_edit(
        &mut self,
        row: usize,
        column: &str,
        value: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.changes.edit_cell(
            row,
            column,
            value,
            &self.loaded_columns,
            &self.loaded_rows,
            &self.schema,
        ) {
            self.changed(cx);
        }
    }

    /// Queues an empty row and returns its index in the grid.
    pub fn queue_insert(&mut self, cx: &mut Context<Self>) -> usize {
        let index = self
            .changes
            .insert_row(self.loaded_columns.len(), self.loaded_rows.len());
        self.changed(cx);
        index
    }

    pub fn queue_delete(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        self.changes
            .delete_rows(rows, &self.loaded_columns, &self.loaded_rows, &self.schema);
        self.grid.update(cx, |g, cx| g.clear_checked(cx));
        self.changed(cx);
    }

    pub fn restore_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.changes.restore_row(row);
        self.changed(cx);
    }

    pub fn revert_change(&mut self, index: usize, cx: &mut Context<Self>) {
        self.changes.revert(index);
        self.changed(cx);
    }

    /// Drops the changes at `indices` (confirmed or discarded).
    pub fn remove_changes(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        self.changes.remove(indices);
        self.changed(cx);
    }

    pub fn discard_changes(&mut self, cx: &mut Context<Self>) {
        self.changes.clear();
        self.changed(cx);
    }

    /// Ticks the row's checkbox (a newly added row starts selected).
    pub fn check_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.grid.update(cx, |g, cx| g.check_row(row, cx));
    }

    pub fn uncheck_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.grid.update(cx, |g, cx| g.uncheck_row(row, cx));
    }

    pub fn flash_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.grid.update(cx, |g, cx| g.flash_row(row, cx));
    }

    pub fn go_to_page(&mut self, page: i64, cx: &mut Context<Self>) {
        let pages = self.total_pages();
        self.page = page.clamp(1, pages);
        self.reload(cx);
    }

    fn total_pages(&self) -> i64 {
        ((self.total + self.page_size - 1) / self.page_size.max(1)).max(1)
    }

    pub fn set_page_size(&mut self, size: i64, cx: &mut Context<Self>) {
        self.page_size = size;
        self.page = 1;
        self.reload(cx);
    }

    /// Header click: ascending first, then toggles.
    pub fn sort_by(&mut self, column: &str, cx: &mut Context<Self>) {
        let asc = !matches!(&self.sort, Some((c, true)) if c == column);
        self.sort = Some((column.to_string(), asc));
        let sort = self.sort.clone();
        self.grid.update(cx, |g, cx| g.set_sort(sort, cx));
        self.reload(cx);
    }

    pub fn sort_state(&self) -> Option<(&str, bool)> {
        self.sort.as_ref().map(|(c, a)| (c.as_str(), *a))
    }

    // ----- menus -----

    fn rebuild_menus(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let row_limit = self.session.read(cx).connection().query_row_limit.max(1) as i64;
        let all_size = row_limit;
        let handle = cx.entity().downgrade();
        let mut entries = Vec::new();
        for size in PAGE_SIZES.into_iter().map(Some).chain([None]) {
            let value = size.unwrap_or(all_size);
            let unavailable = size.is_some() && value > row_limit;
            let label = match size {
                Some(s) => group(s),
                None => format!("All (max {})", group(all_size)),
            };
            let h = handle.clone();
            let mut spec = ItemSpec::new(
                label,
                action(move |_, cx| {
                    let _ = h.update(cx, |this, cx| this.set_page_size(value, cx));
                }),
            )
            .selected(self.page_size == value)
            .disabled(unavailable);
            if unavailable {
                spec = spec.title("Exceeds this connection’s row budget");
            }
            entries.push(Entry::Item(spec));
        }
        self.page_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
        let entries = [("As CSV", Format::Csv), ("As JSON", Format::Json)]
            .into_iter()
            .map(|(label, format)| {
                let h = handle.clone();
                Entry::Item(ItemSpec::new(
                    label,
                    action(move |window, cx| {
                        let _ = h.update(cx, |this, cx| {
                            this.grid
                                .update(cx, |g, cx| g.copy_rows(format, window, cx));
                        });
                    }),
                ))
            })
            .collect();
        self.copy_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
        self.rebuild_poll_menu(cx);
        self.rebuild_export_menu(cx);
    }

    fn rebuild_poll_menu(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        let mut entries = vec![Entry::Section("Auto refresh".into())];
        for choice in std::iter::once(None).chain(POLL_CHOICES.into_iter().map(Some)) {
            let h = handle.clone();
            let label = match choice {
                None => "Off".to_string(),
                Some(seconds) => format!("Every {}", table_settings::poll_label(seconds)),
            };
            entries.push(Entry::Item(
                ItemSpec::new(
                    label,
                    action(move |_, cx| {
                        let _ = h.update(cx, |this, cx| this.set_poll(choice, cx));
                    }),
                )
                .selected(self.poll == choice),
            ));
        }
        self.poll_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
    }

    /// Whole-table formats, plus the checked rows when there are any.
    fn rebuild_export_menu(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        let checked = self.grid.read(cx).checked_rows().len();
        let formats = [
            ("CSV", ExportFormat::Csv),
            ("JSON", ExportFormat::Json),
            ("SQL (INSERT statements)", ExportFormat::Sql),
        ];
        let mut entries = vec![Entry::Section("Whole table".into())];
        for (label, format) in formats {
            let h = handle.clone();
            entries.push(Entry::Item(
                ItemSpec::new(
                    label,
                    action(move |_, cx| {
                        let _ = h.update(cx, |this, cx| this.export_table(format, cx));
                    }),
                )
                .icon(format.icon()),
            ));
        }
        if checked > 0 {
            entries.push(Entry::Separator);
            entries.push(Entry::Section(format!("Selected rows ({checked})")));
            for (label, format) in formats {
                let h = handle.clone();
                entries.push(Entry::Item(
                    ItemSpec::new(
                        label,
                        action(move |_, cx| {
                            let _ = h.update(cx, |this, cx| this.export_selected(format, cx));
                        }),
                    )
                    .icon(format.icon()),
                ));
            }
        }
        self.export_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
    }

    // ----- export -----

    pub fn is_exporting(&self) -> bool {
        self.exporting
    }

    /// Which loaded columns take unquoted numbers in SQL exports.
    fn numeric_columns(&self, columns: &[String]) -> Vec<bool> {
        columns
            .iter()
            .map(|c| {
                self.schema
                    .iter()
                    .find(|s| s.name == *c)
                    .is_some_and(|s| data_text::is_numeric_type(&s.type_name))
            })
            .collect()
    }

    fn export_text(
        &self,
        format: ExportFormat,
        columns: &[String],
        rows: &[Vec<String>],
        cx: &App,
    ) -> String {
        let all: Vec<usize> = (0..rows.len()).collect();
        match format {
            ExportFormat::Csv => data_text::generate(Format::Csv, columns, rows, &all),
            ExportFormat::Json => data_text::generate(Format::Json, columns, rows, &all),
            ExportFormat::Sql => {
                let db_type = self.session.read(cx).connection().db_type.clone();
                data_text::sql_inserts(
                    &self.table,
                    &db_type,
                    columns,
                    &self.numeric_columns(columns),
                    rows,
                )
            }
        }
    }

    /// The checked rows as shown (pending edits applied), shown columns only.
    pub fn export_selected(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        let indices = self.grid.read(cx).checked_rows();
        if indices.is_empty() {
            return;
        }
        let (columns, rows) = self.grid.read(cx).visible_data(&indices);
        let text = self.export_text(format, &columns, &rows, cx);
        cx.emit(TableViewEvent::ExportReady {
            extension: format.extension(),
            text,
            rows: rows.len(),
        });
    }

    /// Every row that matches the current filter, in the current sort order, shown columns only.
    /// Fetched page by page within the connection's row budget per request.
    pub fn export_table(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        let Some(session_id) = self.session.read(cx).session_id().map(str::to_string) else {
            return;
        };
        self.exporting = true;
        cx.notify();
        let backend = cx.global::<Services>().backend.clone();
        let row_limit = self.session.read(cx).connection().query_row_limit.max(1) as i64;
        let size = row_limit.min(100_000) as i32;
        let (table, filters) = (self.table.clone(), self.filters.clone());
        let sort = self.sort.as_ref().map(|(column, asc)| SortState {
            column: column.clone(),
            direction: if *asc { "ASC" } else { "DESC" }.into(),
        });
        cx.spawn(async move |this, cx| {
            let mut columns: Vec<String> = Vec::new();
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut page = 1;
            let outcome: Result<(), String> = loop {
                let task = backend.call({
                    let (session_id, table, filters, sort) = (
                        session_id.clone(),
                        table.clone(),
                        filters.clone(),
                        sort.clone(),
                    );
                    move |s| async move {
                        dbplus_core::ops::db_ops::get_table_data(
                            &s, session_id, table, page, size, filters, sort,
                        )
                        .await
                    }
                });
                match task.await {
                    Ok(response) => {
                        if columns.is_empty() {
                            columns = response.data.columns;
                        }
                        let got = response.data.rows.len();
                        rows.extend(response.data.rows);
                        if got < size as usize || rows.len() as i64 >= response.total_count {
                            break Ok(());
                        }
                        page += 1;
                    }
                    Err(error) => break Err(error),
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.exporting = false;
                match outcome {
                    Ok(()) => {
                        if columns.is_empty() {
                            columns = this.schema.iter().map(|c| c.name.clone()).collect();
                        }
                        let hidden = this.grid.read(cx).hidden_columns().to_vec();
                        let keep: Vec<usize> = (0..columns.len())
                            .filter(|i| !hidden.contains(&columns[*i]))
                            .collect();
                        let shown: Vec<String> = keep.iter().map(|&i| columns[i].clone()).collect();
                        let rows: Vec<Vec<String>> = rows
                            .iter()
                            .map(|row| {
                                keep.iter()
                                    .map(|&i| row.get(i).cloned().unwrap_or_default())
                                    .collect()
                            })
                            .collect();
                        let text = this.export_text(format, &shown, &rows, cx);
                        cx.emit(TableViewEvent::ExportReady {
                            extension: format.extension(),
                            text,
                            rows: rows.len(),
                        });
                    }
                    Err(error) => cx.emit(TableViewEvent::ExportFailed(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// "5s", "1m": the interval on the Refresh chevron.
fn short_poll_label(seconds: u64) -> String {
    if seconds >= 60 && seconds % 60 == 0 {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportFormat {
    Csv,
    Json,
    Sql,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Sql => "sql",
        }
    }

    fn icon(self) -> AppIcon {
        match self {
            ExportFormat::Csv => AppIcon::RiFileTextLine,
            ExportFormat::Json => AppIcon::RiFileCodeLine,
            ExportFormat::Sql => AppIcon::RiDatabase2Line,
        }
    }
}

fn group(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

impl Render for TableView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let now = std::time::Instant::now();
        let angle = self.spin.angle(now);
        if self.spin.is_animating() {
            window.request_animation_frame();
        }
        let filters = self.filter_count();
        let selected = self.grid.read(cx).checked_rows().len();
        let pages = self.total_pages();
        let row_limit = self.session.read(cx).connection().query_row_limit.max(1) as i64;
        let all_selected = self.page_size == row_limit && row_limit > 5000;
        let size_label = if all_selected {
            format!("All rows (max {})", group(row_limit))
        } else {
            format!("{} rows", group(self.page_size))
        };

        let toolbar = h_flex()
            .min_h(r(42.0))
            .flex_none()
            .items_center()
            .px(r(12.0))
            .gap(r(6.0))
            .border_b_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_tertiary))
            .child(
                text_button(&t, "add-row")
                    .bg(accent)
                    .border_color(accent)
                    .text_color(gpui_kit::white())
                    .child(icon(AppIcon::RiAddLine, 14.0, gpui_kit::white()))
                    .child("Insert")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TableViewEvent::InsertRow))),
            )
            .child(self.refresh_split_button(angle, &t, cx))
            .child(
                text_button(&t, "filter")
                    .when(filters > 0, |el| {
                        el.text_color(accent)
                            .border_color(accent)
                            .bg(hsla(t.accent_primary.mix(8.0, t.bg_primary)))
                    })
                    .child(icon(
                        AppIcon::RiFilterLine,
                        14.0,
                        if filters > 0 {
                            accent
                        } else {
                            hsla(t.text_primary)
                        },
                    ))
                    .child("Filter")
                    .when(filters > 0, |el| {
                        el.child(
                            div()
                                .min_w(r(16.0))
                                .h(r(16.0))
                                .px(r(4.0))
                                .rounded_full()
                                .bg(accent)
                                .text_color(gpui_kit::white())
                                .text_size(r(10.56))
                                .font_weight(FontWeight::BOLD)
                                .text_center()
                                .child(filters.to_string()),
                        )
                    })
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TableViewEvent::OpenFilter))),
            )
            .child(self.menu_button(
                "export",
                AppIcon::RiDownloadLine,
                if self.exporting {
                    "Exporting…"
                } else {
                    "Export"
                },
                &self.export_menu,
                &t,
            ))
            .when(selected > 0, |el| {
                el.child(
                    div()
                        .w(px(1.0))
                        .h(r(20.0))
                        .mx(r(8.0))
                        .bg(hsla(t.border_color)),
                )
                .child(
                    text_button(&t, "delete-rows")
                        .text_color(hsla(t.error))
                        .border_color(hsla(t.error.mix(50.0, t.border_color)))
                        .child(icon(AppIcon::RiDeleteBinLine, 14.0, hsla(t.error)))
                        .child(format!("Delete ({selected})"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let rows = this.grid.read(cx).checked_rows();
                            cx.emit(TableViewEvent::DeleteRows(rows));
                        })),
                )
                .child(self.menu_button(
                    "copy",
                    AppIcon::RiFileCopyLine,
                    "Copy",
                    &self.copy_menu,
                    &t,
                ))
            })
            .child(
                h_flex()
                    .ml_auto()
                    .items_center()
                    .gap(r(12.0))
                    .text_size(r(12.8))
                    .text_color(hsla(t.text_secondary))
                    .child(self.columns_picker.clone())
                    .child(
                        h_flex()
                            .items_center()
                            .gap(r(4.0))
                            .child(
                                icon_button(
                                    &t,
                                    "prev-page",
                                    AppIcon::RiArrowLeftSLine,
                                    16.0,
                                    "Previous page",
                                )
                                .opacity(if self.page <= 1 { 0.3 } else { 1.0 })
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if this.page > 1 {
                                            this.go_to_page(this.page - 1, cx);
                                        }
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .min_w(r(64.0))
                                    .text_center()
                                    .child(format!("Page {} of {}", self.page, pages)),
                            )
                            .child(
                                icon_button(
                                    &t,
                                    "next-page",
                                    AppIcon::RiArrowRightSLine,
                                    16.0,
                                    "Next page",
                                )
                                .opacity(if self.page >= pages { 0.3 } else { 1.0 })
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if this.page < pages {
                                            this.go_to_page(this.page + 1, cx);
                                        }
                                    },
                                )),
                            ),
                    )
                    .child(self.menu_button_text("page-size-btn", size_label, &self.page_menu, &t))
                    .child(
                        div()
                            .min_w(r(80.0))
                            .text_right()
                            .child(format!("{} rows", group(self.total))),
                    ),
            );

        let body = if self.loading && !self.has_rows {
            div()
                .p(r(32.0))
                .text_center()
                .text_color(hsla(t.text_secondary))
                .child("Loading...")
                .into_any_element()
        } else if let Some(error) = &self.error {
            div()
                .m(r(16.0))
                .p(r(16.0))
                .rounded(r(4.0))
                .border_1()
                .border_color(hsla(Color::parse("#ff4d4d").expect("colour")))
                .text_color(hsla(Color::parse("#ff4d4d").expect("colour")))
                .child(format!("Error: {error}"))
                .into_any_element()
        } else if !self.has_columns {
            div()
                .p(r(32.0))
                .text_center()
                .text_color(hsla(t.text_muted))
                .child("No data to display")
                .into_any_element()
        } else {
            self.grid.clone().into_any_element()
        };

        v_flex()
            .size_full()
            .child(toolbar)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}

impl TableView {
    /// A toolbar button that opens `menu` below it.
    fn menu_button(
        &self,
        id: &'static str,
        glyph: AppIcon,
        label: &'static str,
        menu: &Entity<MenuButton>,
        t: &crate::theme::Tokens,
    ) -> impl IntoElement {
        let m = menu.clone();
        div()
            .relative()
            .child(
                text_button(t, id)
                    .child(icon(glyph, 14.0, hsla(t.text_primary)))
                    .child(label)
                    .child(icon(AppIcon::RiArrowDownSLine, 12.0, hsla(t.text_primary)))
                    .on_mouse_down(MouseButton::Left, {
                        let m = m.clone();
                        move |_, _, cx| m.update(cx, |m, _| m.press())
                    })
                    .on_click({
                        let m = m.clone();
                        move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
                    }),
            )
            .child(menu.clone())
    }

    /// Refresh, joined to a chevron that opens the auto-refresh menu. While auto refresh is on
    /// the chevron shows the interval in the accent colour.
    fn refresh_split_button(
        &self,
        angle: f32,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let accent = hsla(t.accent_primary);
        let m = self.poll_menu.clone();
        let polling = self.poll;
        div()
            .relative()
            .child(
                h_flex()
                    .child(
                        text_button(&t, "reload")
                            .rounded_r(px(0.0))
                            .child(
                                svg()
                                    .path(AppIcon::LuRefreshCcw.path())
                                    .size(r(14.0))
                                    .flex_none()
                                    .text_color(hsla(t.text_primary))
                                    .with_transformation(Transformation::rotate(radians(angle))),
                            )
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    )
                    .child(
                        text_button(&t, "poll")
                            .ml(px(-1.0))
                            .px(r(6.0))
                            .gap(r(4.0))
                            .rounded_l(px(0.0))
                            .tooltip(crate::ui::buttons::tip("Auto refresh"))
                            .when_some(polling, |el, seconds| {
                                el.text_color(accent)
                                    .border_color(accent)
                                    .bg(hsla(t.accent_primary.mix(8.0, t.bg_primary)))
                                    .child(short_poll_label(seconds))
                            })
                            .child(icon(
                                AppIcon::RiArrowDownSLine,
                                12.0,
                                if polling.is_some() {
                                    accent
                                } else {
                                    hsla(t.text_primary)
                                },
                            ))
                            .on_mouse_down(MouseButton::Left, {
                                let m = m.clone();
                                move |_, _, cx| m.update(cx, |m, _| m.press())
                            })
                            .on_click({
                                let m = m.clone();
                                move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
                            }),
                    ),
            )
            .child(m)
    }

    fn menu_button_text(
        &self,
        id: &'static str,
        label: String,
        menu: &Entity<MenuButton>,
        t: &crate::theme::Tokens,
    ) -> impl IntoElement {
        let m = menu.clone();
        div()
            .relative()
            .child(
                text_button(t, id)
                    .child(label)
                    .child(icon(AppIcon::RiArrowDownSLine, 12.0, hsla(t.text_primary)))
                    .on_mouse_down(MouseButton::Left, {
                        let m = m.clone();
                        move |_, _, cx| m.update(cx, |m, _| m.press())
                    })
                    .on_click({
                        let m = m.clone();
                        move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
                    }),
            )
            .child(menu.clone())
    }
}
