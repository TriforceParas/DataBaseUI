//! A table tab: toolbar (reload, filter, add row, delete / copy / export for selected rows,
//! paging) and the data grid (port of `TableTabView.tsx`, `DataGrid.tsx`, `GridHeader.tsx`,
//! `GridRow.tsx`, `GridCell.tsx`, `useTableData.ts`).

use dbplus_core::models::ColumnSchema;
use dbplus_core::ops::filter::FilterGroup;
use dbplus_core::services::filter_sql::SortState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::changes::{Change, ChangeSet, RowMark};
use super::grid::data_text::Format;
use super::grid::view::{DataGrid, GridEvent, Marks};
use super::session::WorkspaceSession;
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
    Export(Format, Vec<usize>),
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
    sequence: u64,
    /// The page as loaded and the edits waiting to be applied on top of it.
    loaded_columns: Vec<String>,
    loaded_rows: Vec<Vec<String>>,
    changes: ChangeSet,
}

pub(crate) fn text_button(t: &crate::theme::Tokens, id: &'static str) -> Stateful<Div> {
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
        .hover(move |s| s.border_color(hover))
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
        let grid = cx.new(DataGrid::new);
        cx.subscribe(
            &grid,
            |this: &mut Self, _, event: &GridEvent, cx| match event {
                GridEvent::Sort(column) => this.sort_by(column, cx),
                GridEvent::Checked => {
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
            sequence: 0,
            loaded_columns: Vec::new(),
            loaded_rows: Vec::new(),
            changes: ChangeSet::default(),
        };
        view.grid.update(cx, |g, _| g.set_editable(true));
        view.rebuild_menus(window, cx);
        view.reload(cx);
        view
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
                        this.grid.update(cx, |g, cx| {
                            g.set_data(columns, rows, &primary, &foreign, cx)
                        });
                        this.refresh_display(cx);
                        cx.emit(TableViewEvent::Logged {
                            query,
                            ok: true,
                            error: None,
                            rows: count,
                        });
                    }
                    Err(error) => {
                        this.error = Some(error.clone());
                        cx.emit(TableViewEvent::Logged {
                            query,
                            ok: false,
                            error: Some(error),
                            rows: 0,
                        });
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
        for (menu, copy) in [(&self.copy_menu, true), (&self.export_menu, false)] {
            let entries = [("As CSV", Format::Csv), ("As JSON", Format::Json)]
                .into_iter()
                .map(|(label, format)| {
                    let h = handle.clone();
                    Entry::Item(ItemSpec::new(
                        label,
                        action(move |window, cx| {
                            let _ = h.update(cx, |this, cx| {
                                if copy {
                                    this.grid
                                        .update(cx, |g, cx| g.copy_rows(format, window, cx));
                                } else {
                                    let indices = this.grid.read(cx).checked_rows();
                                    cx.emit(TableViewEvent::Export(format, indices));
                                }
                            });
                        }),
                    ))
                })
                .collect();
            menu.update(cx, |m, cx| m.set_entries(entries, cx));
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
                    .child("Add row")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TableViewEvent::InsertRow))),
            )
            .child(
                text_button(&t, "reload")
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
                .child(self.menu_button(
                    "export",
                    AppIcon::RiDownloadLine,
                    "Export",
                    &self.export_menu,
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
    fn menu_button(
        &self,
        id: &'static str,
        glyph: AppIcon,
        label: &'static str,
        menu: &Entity<MenuButton>,
        t: &crate::theme::Tokens,
    ) -> impl IntoElement {
        let menu = menu.clone();
        text_button(t, id)
            .child(icon(glyph, 14.0, hsla(t.text_primary)))
            .child(label)
            .on_mouse_down(MouseButton::Left, {
                let m = menu.clone();
                move |_, _, cx| m.update(cx, |m, _| m.press())
            })
            .on_click({
                let m = menu.clone();
                move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
            })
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
