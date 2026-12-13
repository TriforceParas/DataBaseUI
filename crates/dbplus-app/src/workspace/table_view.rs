//! A table tab: toolbar (reload, filter, add row, delete / copy / export for selected rows,
//! paging) and the data grid (port of `TableTabView.tsx`, `DataGrid.tsx`, `GridHeader.tsx`,
//! `GridRow.tsx`, `GridCell.tsx`, `useTableData.ts`).

use dbplus_core::models::ColumnSchema;
use dbplus_core::ops::filter::FilterGroup;
use dbplus_core::services::filter_sql::SortState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::grid::data_text::{self, Format};
use super::grid::model::{self, Cell, CellSelection, Move, RowSelection};
use super::session::WorkspaceSession;
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::buttons::icon_button;
use crate::ui::icon_names::AppIcon;
use crate::ui::refresh_spin::RefreshSpin;
use crate::ui::{icon, r};

pub const ROW_HEIGHT: f32 = 31.0;
const CHECK_WIDTH: f32 = 36.0;
const PAGE_SIZES: [i64; 4] = [200, 500, 1000, 5000];

pub enum TableViewEvent {
    /// Toolbar actions that belong to the editing workflow (phase 6) or file export (phase 8).
    InsertRow,
    DeleteRows(Vec<usize>),
    OpenFilter,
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
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    widths: Vec<f32>,
    loading: bool,
    error: Option<String>,
    page: i64,
    page_size: i64,
    total: i64,
    sort: Option<(String, bool)>,
    schema: Vec<ColumnSchema>,
    filters: FilterGroup,
    cells: CellSelection,
    checked: RowSelection,
    dragging: bool,
    spin: RefreshSpin,
    focus: FocusHandle,
    list: UniformListScrollHandle,
    h_scroll: ScrollHandle,
    page_menu: Entity<MenuButton>,
    copy_menu: Entity<MenuButton>,
    export_menu: Entity<MenuButton>,
    sequence: u64,
}

fn text_button(t: &crate::theme::Tokens, id: &'static str) -> Stateful<Div> {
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
        });
        let copy_menu =
            cx.new(|cx| MenuButton::new("copy-menu", |_| div().into_any_element(), vec![], cx));
        let export_menu =
            cx.new(|cx| MenuButton::new("export-menu", |_| div().into_any_element(), vec![], cx));
        let mut view = Self {
            session,
            table,
            columns: Vec::new(),
            rows: Vec::new(),
            widths: Vec::new(),
            loading: false,
            error: None,
            page: 1,
            page_size,
            total: 0,
            sort: None,
            schema: Vec::new(),
            filters: dbplus_core::features::filter_model::empty_filter_group(),
            cells: CellSelection::default(),
            checked: RowSelection::default(),
            dragging: false,
            spin: RefreshSpin::default(),
            focus: cx.focus_handle(),
            list: UniformListScrollHandle::new(),
            h_scroll: ScrollHandle::new(),
            page_menu,
            copy_menu,
            export_menu,
            sequence: 0,
        };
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

    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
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

    pub fn checked_rows(&self) -> Vec<usize> {
        self.checked.indices()
    }

    pub fn toggle_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.checked.toggle(row);
        self.rebuild_menus_lazy(cx);
        cx.notify();
    }

    pub fn set_filters(&mut self, filters: FilterGroup, cx: &mut Context<Self>) {
        self.filters = filters;
        self.page = 1;
        self.reload(cx);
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
                        this.rows = response.data.rows;
                        this.widths = this.measure(&columns);
                        this.columns = columns;
                        this.cells.clear();
                        this.checked.clear();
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

    fn measure(&self, columns: &[String]) -> Vec<f32> {
        columns
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let icons = self
                    .schema
                    .iter()
                    .any(|c| &c.name == name && (c.is_primary_key || c.foreign_key.is_some()));
                model::column_width(
                    name,
                    self.rows
                        .iter()
                        .take(100)
                        .map(|row| row.get(i).map_or(0, |v| v.chars().count())),
                    icons,
                )
            })
            .collect()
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
        self.reload(cx);
    }

    pub fn sort_state(&self) -> Option<(&str, bool)> {
        self.sort.as_ref().map(|(c, a)| (c.as_str(), *a))
    }

    // ----- selection and clipboard -----

    pub fn press_cell(
        &mut self,
        cell: Cell,
        ctrl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.dragging = true;
        self.cells.press(cell, ctrl);
        cx.notify();
    }

    pub fn enter_cell(&mut self, cell: Cell, cx: &mut Context<Self>) {
        if self.dragging {
            self.cells.drag_to(cell);
            cx.notify();
        }
    }

    pub fn selected_cells(&self) -> &CellSelection {
        &self.cells
    }

    pub fn selection_text(&self) -> String {
        self.cells.tsv(&self.rows)
    }

    /// Ctrl+C: copies the selected cells, asking first when sensitive columns are included.
    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.selection_text();
        if text.is_empty() {
            return;
        }
        let names: Vec<&str> = self
            .cells
            .columns()
            .into_iter()
            .filter_map(|i| self.columns.get(i).map(String::as_str))
            .collect();
        let sensitive = model::sensitive_columns(names);
        if sensitive.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Copy sensitive data?",
                format!(
                    "The selection includes likely sensitive fields: {}.\n\nCopy them to the system clipboard? DB+ will clear this value after 60 seconds if it has not changed.",
                    sensitive.join(", ")
                ),
            )
            .confirm_label("Copy anyway"),
        );
        cx.spawn(async move |_, cx| {
            if ask.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())));
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                cx.update(|cx| {
                    let same = cx.read_from_clipboard().and_then(|c| c.text()).as_deref()
                        == Some(text.as_str());
                    if same {
                        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
                    }
                });
            }
        })
        .detach();
    }

    fn copy_rows(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let indices = self.checked.indices();
        if indices.is_empty() {
            return;
        }
        let text = data_text::generate(format, &self.columns, &self.rows, &indices);
        let sensitive = model::sensitive_columns(self.columns.iter().map(String::as_str));
        if sensitive.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Copy sensitive data?",
                format!(
                    "The selection includes likely sensitive fields: {}.\n\nCopy them to the system clipboard? DB+ will clear this value after 60 seconds if it has not changed.",
                    sensitive.join(", ")
                ),
            )
            .confirm_label("Copy anyway"),
        );
        cx.spawn(async move |_, cx| {
            if ask.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        match (key, ctrl) {
            ("c", true) => self.copy_selection(window, cx),
            ("escape", _) => {
                self.cells.clear();
                cx.notify();
            }
            ("up" | "down" | "left" | "right", _) => {
                let direction = match key {
                    "up" => Move::Up,
                    "down" => Move::Down,
                    "left" => Move::Left,
                    _ => Move::Right,
                };
                let (rows, cols) = (self.rows.len(), self.columns.len());
                if self.cells.step(direction, ctrl, rows, cols) {
                    if let Some(last) = self.cells.last() {
                        self.list.scroll_to_item(last.row, ScrollStrategy::Nearest);
                    }
                    cx.notify();
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // ----- menus -----

    fn rebuild_menus_lazy(&mut self, cx: &mut Context<Self>) {
        // Only the entry text depends on selection; the handlers read the live selection.
        let _ = cx;
    }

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
                                    this.copy_rows(format, window, cx);
                                } else {
                                    let indices = this.checked.indices();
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
        let selected = self.checked.len();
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
            .child(
                text_button(&t, "add-row")
                    .bg(accent)
                    .border_color(accent)
                    .text_color(gpui_kit::white())
                    .child(icon(AppIcon::RiAddLine, 14.0, gpui_kit::white()))
                    .child("Add row")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TableViewEvent::InsertRow))),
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
                            let rows = this.checked.indices();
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

        let body = if self.loading && self.rows.is_empty() {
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
        } else if self.columns.is_empty() {
            div()
                .p(r(32.0))
                .text_center()
                .text_color(hsla(t.text_muted))
                .child("No data to display")
                .into_any_element()
        } else {
            self.grid(&t, cx).into_any_element()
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
            .on_click(move |_, window, cx| menu.update(cx, |m, cx| m.open(window, cx)))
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
                    .on_click(move |_, window, cx| m.update(cx, |m, cx| m.open(window, cx))),
            )
            .child(menu.clone())
    }

    fn grid(&mut self, t: &crate::theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *t;
        let widths = self.widths.clone();
        let total_width: f32 = CHECK_WIDTH + widths.iter().sum::<f32>();
        let rows = self.rows.len();
        let all = self.checked.all_selected(rows);
        let some = self.checked.indeterminate(rows);
        let pks: Vec<bool> = self
            .columns
            .iter()
            .map(|c| self.schema.iter().any(|s| &s.name == c && s.is_primary_key))
            .collect();
        let fks: Vec<bool> = self
            .columns
            .iter()
            .map(|c| {
                self.schema
                    .iter()
                    .any(|s| &s.name == c && s.foreign_key.is_some())
            })
            .collect();
        let header_bg = hsla(t.bg_secondary);
        let header = h_flex()
            .h(r(31.0))
            .w(px(total_width))
            .flex_none()
            .bg(header_bg)
            .child(
                div()
                    .id("select-all")
                    .w(r(CHECK_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_r_1()
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .cursor_pointer()
                    .child(checkbox(&t, all, some))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if all {
                            this.checked.clear();
                        } else {
                            let n = this.rows.len();
                            this.checked.select_all(n);
                        }
                        cx.notify();
                    })),
            )
            .children(self.columns.iter().enumerate().map(|(i, name)| {
                let column = name.clone();
                let sorted = self
                    .sort
                    .as_ref()
                    .filter(|(c, _)| c == name)
                    .map(|(_, asc)| *asc);
                h_flex()
                    .id(SharedString::from(format!("th-{i}")))
                    .group("th")
                    .w(r(widths[i]))
                    .flex_none()
                    .px(r(12.0))
                    .items_center()
                    .justify_between()
                    .gap(r(8.0))
                    .border_r_1()
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .text_size(r(12.48))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hsla(t.text_secondary))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(move |s| {
                        s.text_color(hsla(t.text_primary))
                            .bg(hsla(t.bg_tertiary.mix(60.0, t.bg_secondary)))
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .gap(r(6.0))
                            .child(name.clone())
                            .when(pks[i], |el| {
                                el.child(icon(
                                    AppIcon::RiKey2Line,
                                    12.0,
                                    hsla(Color::parse("#f59e0b").expect("colour")),
                                ))
                            })
                            .when(fks[i], |el| {
                                el.child(icon(
                                    AppIcon::RiLink,
                                    12.0,
                                    hsla(Color::parse("#3b82f6").expect("colour")),
                                ))
                            }),
                    )
                    .child(
                        v_flex()
                            .h(r(10.0))
                            .justify_center()
                            .opacity(if sorted.is_some() { 0.9 } else { 0.0 })
                            .group_hover("th", |s| s.opacity(0.6))
                            .child(icon(
                                AppIcon::RiArrowUpSLine,
                                8.0,
                                if sorted == Some(true) {
                                    hsla(t.accent_primary)
                                } else {
                                    hsla(t.text_secondary)
                                },
                            ))
                            .child(icon(
                                AppIcon::RiArrowDownSLine,
                                8.0,
                                if sorted == Some(false) {
                                    hsla(t.accent_primary)
                                } else {
                                    hsla(t.text_secondary)
                                },
                            )),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.sort_by(&column, cx)))
            }));

        let body: AnyElement = if rows == 0 {
            div()
                .w(px(total_width))
                .p(r(32.0))
                .text_center()
                .italic()
                .text_color(hsla(t.text_muted))
                .child("No data in Table")
                .into_any_element()
        } else {
            uniform_list(
                "grid-rows",
                rows,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|row| this.render_row(row, &t, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .w(px(total_width))
            .flex_1()
            .track_scroll(&self.list)
            .into_any_element()
        };

        div()
            .id("grid")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(
                div()
                    .id("grid-h")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.h_scroll)
                    .child(
                        v_flex()
                            .h_full()
                            .w(px(total_width))
                            .child(header)
                            .child(body),
                    ),
            )
    }

    fn render_row(
        &self,
        row: usize,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let checked = self.checked.contains(row);
        let accent = hsla(t.accent_primary);
        let values = &self.rows[row];
        h_flex()
            .id(SharedString::from(format!("row-{row}")))
            .group("row")
            .h(r(ROW_HEIGHT))
            .flex_none()
            .child(
                div()
                    .id(SharedString::from(format!("check-{row}")))
                    .w(r(CHECK_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_r_1()
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .bg(if checked {
                        hsla(t.accent_primary.mix(10.0, t.bg_secondary))
                    } else {
                        hsla(t.bg_secondary)
                    })
                    .cursor_pointer()
                    .child(checkbox(&t, checked, false))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_row(row, cx))),
            )
            .children(values.iter().enumerate().map(|(col, value)| {
                let selected = self.cells.contains(row, col);
                let active = self.cells.is_active(row, col);
                let null = model::is_null(value);
                let border = hsla(t.border_color.with_alpha(0.7));
                div()
                    .id(SharedString::from(format!("cell-{row}-{col}")))
                    .w(r(self.widths.get(col).copied().unwrap_or(120.0)))
                    .h_full()
                    .flex_none()
                    .px(r(12.0))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(r(13.6))
                    .border_r_1()
                    .border_b_1()
                    .border_color(border)
                    .cursor(CursorStyle::Crosshair)
                    .text_color(if null {
                        hsla(t.text_muted)
                    } else {
                        hsla(t.text_primary)
                    })
                    .when(null, |el| el.italic())
                    .when(checked, |el| el.bg(hsla(t.accent_primary.with_alpha(0.10))))
                    .when(!checked, |el| {
                        el.group_hover("row", move |s| s.bg(hsla(t.bg_tertiary.with_alpha(0.45))))
                    })
                    .when(selected, |el| {
                        el.bg(hsla(t.accent_primary.with_alpha(0.16)))
                    })
                    .when(active, |el| el.border_2().border_color(accent))
                    .child(model::display(value).to_string())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_cell(
                                Cell { row, col },
                                event.modifiers.control || event.modifiers.platform,
                                window,
                                cx,
                            );
                        }),
                    )
                    .on_mouse_move(
                        cx.listener(move |this, _, _, cx| this.enter_cell(Cell { row, col }, cx)),
                    )
            }))
            .into_any_element()
    }
}

fn checkbox(t: &crate::theme::Tokens, checked: bool, indeterminate: bool) -> impl IntoElement {
    let accent = hsla(t.accent_primary);
    div()
        .size(r(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(3.0))
        .border_1()
        .border_color(if checked || indeterminate {
            accent
        } else {
            hsla(t.border_color)
        })
        .when(checked || indeterminate, |el| el.bg(accent))
        .when(checked, |el| {
            el.child(icon(AppIcon::RiCheckLine, 11.0, gpui_kit::white()))
        })
        .when(indeterminate, |el| {
            el.child(div().w(r(8.0)).h(px(2.0)).bg(gpui_kit::white()))
        })
}
