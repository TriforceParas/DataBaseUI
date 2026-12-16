//! A table tab: toolbar (insert, refresh with auto-refresh, filter, export, delete / copy for
//! selected rows, column visibility, paging) and the data grid.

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
use super::session::{SessionEvent, WorkspaceSession};
use super::table_settings::{self, TableSettings, TableSettingsStore, POLL_CHOICES};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::buttons::icon_button;
use crate::ui::icon_names::AppIcon;
use crate::ui::refresh_spin::RefreshSpin;
use crate::ui::{icon, r};

mod export;
mod menus;
mod pending;

pub use export::ExportFormat;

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
    /// The page load in flight; a new load or closing the tab cancels it.
    load_task: Option<Task<()>>,
    exporting: bool,
    sequence: u64,
    /// The page as loaded and the edits waiting to be applied on top of it.
    loaded_columns: Vec<String>,
    loaded_rows: Vec<Vec<String>>,
    changes: ChangeSet,
    /// Where the Filter button was last drawn: the filter builder opens below it.
    filter_button: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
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
        // A tab drawn while the connection is still opening (a remembered tab at startup) could
        // not load yet: load it once the session is usable. A view that already shows data keeps
        // it (and its pending edits) when the session is replaced.
        cx.subscribe(&session, |this: &mut Self, _, event: &SessionEvent, cx| {
            let SessionEvent::Changed = event;
            if !this.has_columns || this.error.is_some() {
                this.reload(cx);
            }
        })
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
        let saved = cx.global::<TableSettingsStore>().get(&settings_key);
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
            load_task: None,
            exporting: false,
            sequence: 0,
            loaded_columns: Vec::new(),
            loaded_rows: Vec::new(),
            changes: ChangeSet::default(),
            filter_button: Default::default(),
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
        cx.global_mut::<TableSettingsStore>().set(&key, settings);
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

    /// The Filter button's bounds as last drawn (empty before the first frame).
    pub fn filter_button_bounds(&self) -> Bounds<Pixels> {
        self.filter_button.get()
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
        let Some(session_id) = self.session.read(cx).session_id().cloned() else {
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
        self.load_task = Some(cx.spawn(async move |this, cx| {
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
                        let error = error.into_message();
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
        }));
    }

    // ----- paging and sorting -----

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
}

fn group(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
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
                    .relative()
                    .child({
                        let cell = self.filter_button.clone();
                        canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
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
