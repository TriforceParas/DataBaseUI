//! The data grid shared by table tabs and query results (port of `DataGrid.tsx`, `GridHeader.tsx`,
//! `GridRow.tsx`, `GridCell.tsx`): sticky header with PK/FK icons and sort arrows, row checkboxes,
//! cell selection by click, drag and keys, and protected copy.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::data_text::{self, Format};
use super::model::{self, Cell, CellSelection, Move, RowSelection};
use crate::dialogs::{self, DialogOptions};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub const ROW_HEIGHT: f32 = 31.0;
pub const CHECK_WIDTH: f32 = 36.0;

pub enum GridEvent {
    /// A header was clicked; the owner decides how to sort.
    Sort(String),
    /// The set of checked rows changed.
    Checked,
}

impl EventEmitter<GridEvent> for DataGrid {}

pub struct DataGrid {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    widths: Vec<f32>,
    pks: Vec<bool>,
    fks: Vec<bool>,
    sort: Option<(String, bool)>,
    cells: CellSelection,
    checked: RowSelection,
    dragging: bool,
    focus: FocusHandle,
    list: UniformListScrollHandle,
    h_scroll: ScrollHandle,
}

impl DataGrid {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            columns: Vec::new(),
            rows: Vec::new(),
            widths: Vec::new(),
            pks: Vec::new(),
            fks: Vec::new(),
            sort: None,
            cells: CellSelection::default(),
            checked: RowSelection::default(),
            dragging: false,
            focus: cx.focus_handle(),
            list: UniformListScrollHandle::new(),
            h_scroll: ScrollHandle::new(),
        }
    }

    /// Replaces the data and clears both selections. `keys` names the primary and foreign key
    /// columns shown with icons.
    pub fn set_data(
        &mut self,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        primary: &[String],
        foreign: &[String],
        cx: &mut Context<Self>,
    ) {
        let icons: Vec<bool> = columns
            .iter()
            .map(|c| primary.contains(c) || foreign.contains(c))
            .collect();
        self.widths = columns
            .iter()
            .enumerate()
            .map(|(i, name)| {
                model::column_width(
                    name,
                    rows.iter()
                        .take(100)
                        .map(|row| row.get(i).map_or(0, |v| v.chars().count())),
                    icons[i],
                )
            })
            .collect();
        self.pks = columns.iter().map(|c| primary.contains(c)).collect();
        self.fks = columns.iter().map(|c| foreign.contains(c)).collect();
        self.columns = columns;
        self.rows = rows;
        self.cells.clear();
        self.checked.clear();
        cx.notify();
    }

    pub fn set_sort(&mut self, sort: Option<(String, bool)>, cx: &mut Context<Self>) {
        self.sort = sort;
        cx.notify();
    }

    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
    }

    pub fn checked_rows(&self) -> Vec<usize> {
        self.checked.indices()
    }

    pub fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.checked.clear();
        cx.emit(GridEvent::Checked);
        cx.notify();
    }

    pub fn toggle_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.checked.toggle(row);
        cx.emit(GridEvent::Checked);
        cx.notify();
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

    pub fn copy_rows(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let indices = self.checked.indices();
        self.copy_indices(format, indices, window, cx);
    }

    /// The checked rows, or every row when none are checked (results pane "Copy").
    pub fn copy_all_or_checked(
        &mut self,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut indices = self.checked.indices();
        if indices.is_empty() {
            indices = (0..self.rows.len()).collect();
        }
        self.copy_indices(format, indices, window, cx);
    }

    fn copy_indices(
        &mut self,
        format: Format,
        indices: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
}

impl Render for DataGrid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        self.grid(&t, cx)
    }
}

impl DataGrid {
    fn grid(&mut self, t: &crate::theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *t;
        let widths = self.widths.clone();
        let total_width: f32 = CHECK_WIDTH + widths.iter().sum::<f32>();
        let rows = self.rows.len();
        let all = self.checked.all_selected(rows);
        let some = self.checked.indeterminate(rows);
        let (pks, fks) = (self.pks.clone(), self.fks.clone());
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
                        cx.emit(GridEvent::Checked);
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
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(GridEvent::Sort(column.clone()))),
                    )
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
