//! The data grid shared by table tabs and query results: sticky header with PK/FK icons and sort
//! arrows, row checkboxes, cell selection by click, drag and keys, and protected copy.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::data_text::{self, Format};
use super::model::{self, Cell, CellSelection, Move, RowSelection};
use crate::actions::{grid, popup};
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, show_context_menu, Entry, ItemSpec};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::easing;
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::keys::KEYS;
use crate::ui::{icon, r};
use crate::workspace::changes::RowMark;

pub const ROW_HEIGHT: f32 = 31.0;
pub const CHECK_WIDTH: f32 = 36.0;

pub enum GridEvent {
    /// A header was clicked; the owner decides how to sort.
    Sort(String),
    /// The set of checked rows changed.
    Checked,
    /// A cell was edited (`None` = NULL). Only emitted by editable grids.
    Edit {
        row: usize,
        column: String,
        value: Option<String>,
    },
    /// "Delete row" / "Remove new row" from the context menu.
    DeleteRow(usize),
    /// "Restore row" from the context menu.
    RestoreRow(usize),
}

/// Pending-change highlighting (`GridRow` / `GridCell`): updated cells and inserted or deleted
/// rows.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub updated: HashSet<(usize, usize)>,
    pub rows: HashMap<usize, RowMark>,
}

/// How long a flashed row fades (`highlightFade`).
pub const FLASH: Duration = Duration::from_secs(2);

/// The floating cell editor.
struct CellEditor {
    row: usize,
    col: usize,
    text: Entity<TextareaState>,
    /// When it opened, for the 0.12 s pop-in (AN-10).
    opened: std::time::Instant,
    _subscription: Subscription,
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
    editable: bool,
    marks: Marks,
    editor: Option<CellEditor>,
    flash: Option<(usize, Instant)>,
    /// Column names the user hid, and their indexes in `columns`.
    hidden_names: Vec<String>,
    hidden: HashSet<usize>,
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
            editable: false,
            marks: Marks::default(),
            editor: None,
            flash: None,
            hidden_names: Vec::new(),
            hidden: HashSet::new(),
        }
    }

    /// Table tabs are editable; query results are not.
    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
    }

    /// Replaces the shown rows (loaded rows with pending edits applied, plus inserted rows) and the
    /// highlighting, keeping selection and scroll.
    pub fn set_display(&mut self, rows: Vec<Vec<String>>, marks: Marks, cx: &mut Context<Self>) {
        self.rows = rows;
        self.marks = marks;
        let count = self.rows.len();
        self.checked.retain_below(count);
        self.editor = None;
        cx.notify();
    }

    /// Briefly highlights a row after it was changed (`flashRow`).
    pub fn flash_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.flash = Some((row, Instant::now()));
        cx.notify();
    }

    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    /// The cell the editor is open on.
    pub fn editing_cell(&self) -> Option<Cell> {
        self.editor.as_ref().map(|e| Cell {
            row: e.row,
            col: e.col,
        })
    }

    /// Text in the open editor.
    pub fn editor_text(&self, cx: &App) -> Option<String> {
        self.editor
            .as_ref()
            .map(|e| e.text.read(cx).value().to_string())
    }

    pub fn set_editor_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            let text = text.to_string();
            editor
                .text
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
    }

    /// Opens the editor over a cell (double-click, Enter, "Edit cell").
    pub fn start_edit(&mut self, cell: Cell, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let Some(value) = self
            .rows
            .get(cell.row)
            .and_then(|r| r.get(cell.col))
            .cloned()
        else {
            return;
        };
        let text = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true));
        let end = value.len();
        text.update(cx, |state, cx| {
            state.set_value(value, window, cx);
            state.set_selected_range(end..end, cx);
        });
        let subscription = cx.subscribe_in(
            &text,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                // Shift+Enter inserts a newline but still reports PressEnter; only a plain or
                // Enter saves; Shift+Enter is a newline unless Ctrl/Cmd is held.
                InputEvent::PressEnter { secondary, shift } if *secondary || !*shift => {
                    this.finish_edit(true, window, cx)
                }
                InputEvent::Blur => this.finish_edit(true, window, cx),
                _ => cx.notify(),
            },
        );
        let focus = text.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.cells.press(cell, false);
        self.editor = Some(CellEditor {
            row: cell.row,
            col: cell.col,
            text,
            opened: cx.background_executor().now(),
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Saves or abandons the open editor; always returns focus to the grid.
    pub fn finish_edit(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        if save {
            let value = editor.text.read(cx).value().to_string();
            if let Some(column) = self.columns.get(editor.col) {
                cx.emit(GridEvent::Edit {
                    row: editor.row,
                    column: column.clone(),
                    value: if model::is_null(&value) {
                        None
                    } else {
                        Some(value)
                    },
                });
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Ctrl+V: pastes a tab/newline separated block starting at the last selected cell.
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let Some(start) = self.cells.last() else {
            return;
        };
        for (ri, line) in text.split('\n').enumerate() {
            let row = start.row + ri;
            if row >= self.rows.len() {
                break;
            }
            let targets: Vec<usize> = (start.col..self.columns.len())
                .filter(|c| self.is_visible(*c))
                .collect();
            for (ci, value) in line.split('\t').enumerate() {
                let Some(column) = targets.get(ci).and_then(|&c| self.columns.get(c)) else {
                    break;
                };
                cx.emit(GridEvent::Edit {
                    row,
                    column: column.clone(),
                    value: (!value.is_empty()).then(|| value.to_string()),
                });
            }
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.paste_text(&text, cx);
        }
    }

    fn cell_menu(
        &mut self,
        cell: Cell,
        window: &mut Window,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.cells.contains(cell.row, cell.col) {
            self.cells.press(cell, false);
        }
        let this = cx.entity();
        let mut entries: Vec<Entry<crate::menu::Action>> = Vec::new();
        entries.push(Entry::Item(
            ItemSpec::new("Copy", {
                let this = this.clone();
                action(move |window, cx| this.update(cx, |g, cx| g.copy_selection(window, cx)))
            })
            .icon(AppIcon::RiFileCopyLine)
            .hint(KEYS.chord("C")),
        ));
        if self.editable {
            entries.push(Entry::Item(
                ItemSpec::new("Edit cell", {
                    let this = this.clone();
                    action(move |window, cx| {
                        this.update(cx, |g, cx| g.start_edit(cell, window, cx))
                    })
                })
                .icon(AppIcon::RiPencilLine)
                .hint(KEYS.enter),
            ));
        }
        let checked = self.checked.contains(cell.row);
        entries.push(Entry::Item(
            ItemSpec::new(
                if checked {
                    "Deselect row"
                } else {
                    "Select row"
                },
                {
                    let this = this.clone();
                    action(move |_, cx| this.update(cx, |g, cx| g.toggle_row(cell.row, cx)))
                },
            )
            .icon(AppIcon::RiCursorLine),
        ));
        if self.editable {
            let mark = self.marks.rows.get(&cell.row).copied();
            entries.push(Entry::Separator);
            if mark == Some(RowMark::Deleted) {
                entries.push(Entry::Item(
                    ItemSpec::new("Restore row", {
                        let this = this.clone();
                        action(move |_, cx| {
                            this.update(cx, |_, cx| cx.emit(GridEvent::RestoreRow(cell.row)))
                        })
                    })
                    .icon(AppIcon::RiRefreshLine),
                ));
            } else {
                entries.push(Entry::Item(
                    ItemSpec::new(
                        if mark == Some(RowMark::Inserted) {
                            "Remove new row"
                        } else {
                            "Delete row"
                        },
                        {
                            let this = this.clone();
                            action(move |_, cx| {
                                this.update(cx, |_, cx| cx.emit(GridEvent::DeleteRow(cell.row)))
                            })
                        },
                    )
                    .danger()
                    .icon(AppIcon::RiDeleteBinLine),
                ));
            }
        }
        show_context_menu(window, cx, position, entries);
    }

    /// Replaces the data and clears both selections. `keys` names the primary and foreign key
    /// columns shown with icons.
    pub fn set_data(
        &mut self,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        primary: &[String],
        foreign: &[String],
        keep_selection: bool,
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
        let same_columns = self.columns == columns;
        self.columns = columns;
        self.rows = rows;
        self.hidden = self.hidden_indexes();
        if keep_selection && same_columns {
            // An automatic refresh of the same table keeps what the user selected.
            let count = self.rows.len();
            self.checked.retain_below(count);
            self.cells.retain_below(count);
        } else {
            self.cells.clear();
            self.checked.clear();
        }
        // The editor points at a cell of the old data.
        self.editor = None;
        cx.emit(GridEvent::Checked);
        cx.notify();
    }

    /// Hides these columns (by name; names not in the data are kept for when they return).
    pub fn set_hidden_columns(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        self.hidden_names = names;
        self.hidden = self.hidden_indexes();
        self.cells.clear();
        cx.notify();
    }

    pub fn hidden_columns(&self) -> &[String] {
        &self.hidden_names
    }

    fn hidden_indexes(&self) -> HashSet<usize> {
        self.columns
            .iter()
            .enumerate()
            .filter(|(_, c)| self.hidden_names.contains(c))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn is_visible(&self, col: usize) -> bool {
        !self.hidden.contains(&col)
    }

    /// The shown columns and, for each of `indices`, the shown values of that row.
    pub fn visible_data(&self, indices: &[usize]) -> (Vec<String>, Vec<Vec<String>>) {
        let keep: Vec<usize> = (0..self.columns.len())
            .filter(|c| self.is_visible(*c))
            .collect();
        let columns = keep.iter().map(|&c| self.columns[c].clone()).collect();
        let rows = indices
            .iter()
            .filter_map(|&i| self.rows.get(i))
            .map(|row| {
                keep.iter()
                    .map(|&c| row.get(c).cloned().unwrap_or_default())
                    .collect()
            })
            .collect();
        (columns, rows)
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

    pub fn check_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.checked.contains(row) {
            self.checked.toggle(row);
        }
        cx.emit(GridEvent::Checked);
        cx.notify();
    }

    pub fn uncheck_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.checked.contains(row) {
            self.checked.toggle(row);
        }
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

    pub fn selection_text(&self) -> String {
        self.cells.tsv_visible(&self.rows, |c| self.is_visible(c))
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
            .filter(|i| self.is_visible(*i))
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
        let (columns, rows) = self.visible_data(&indices);
        let all: Vec<usize> = (0..rows.len()).collect();
        let text = data_text::generate(format, &columns, &rows, &all);
        let sensitive = model::sensitive_columns(columns.iter().map(String::as_str));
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

    /// Escape: cancels the cell edit, or clears the cell selection.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.finish_edit(false, window, cx);
        } else {
            self.cells.clear();
            cx.notify();
        }
    }

    /// The other grid keys belong to the cell editor while it is open.
    fn editing(&self, cx: &mut Context<Self>) -> bool {
        if self.editor.is_some() {
            cx.propagate();
        }
        self.editor.is_some()
    }

    fn edit_selected_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cells.last() {
            Some(cell) if self.editable && !self.editing(cx) => self.start_edit(cell, window, cx),
            _ => cx.propagate(),
        }
    }

    /// Arrow keys; with Ctrl/Cmd (`jump`) to the first or last row or column.
    fn step(&mut self, direction: Move, jump: bool, cx: &mut Context<Self>) {
        if self.editing(cx) {
            return;
        }
        let (rows, cols) = (self.rows.len(), self.columns.len());
        let hidden = self.hidden.clone();
        if self
            .cells
            .step_visible(direction, jump, rows, cols, |c| !hidden.contains(&c))
        {
            if let Some(last) = self.cells.last() {
                self.list.scroll_to_item(last.row, ScrollStrategy::Nearest);
            }
            cx.notify();
        }
    }
}

impl Render for DataGrid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        if let Some((_, started)) = self.flash {
            if started.elapsed() >= FLASH {
                self.flash = None;
            } else {
                window.request_animation_frame();
            }
        }
        let unit = f32::from(window.rem_size()) / 16.0;
        self.grid(&t, unit, window, cx)
    }
}

impl DataGrid {
    fn grid(
        &mut self,
        t: &crate::theme::Tokens,
        unit: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let widths = self.widths.clone();
        let hidden = self.hidden.clone();
        let total_width: f32 = CHECK_WIDTH
            + widths
                .iter()
                .enumerate()
                .filter(|(i, _)| !hidden.contains(i))
                .map(|(_, w)| w)
                .sum::<f32>();
        let rows = self.rows.len();
        let all = self.checked.all_selected(rows);
        let some = self.checked.indeterminate(rows);
        let (pks, fks) = (self.pks.clone(), self.fks.clone());
        let header_bg = hsla(t.bg_secondary);
        let header = h_flex()
            .h(r(31.0))
            .w(r(total_width))
            .flex_none()
            .bg(header_bg)
            .child(
                div()
                    .id("select-all")
                    .w(r(CHECK_WIDTH))
                    .h_full()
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
            .children(
                self.columns
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !hidden.contains(i))
                    .map(|(i, name)| {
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
                            .h_full()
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
                                            hsla(crate::theme::palette::PK),
                                        ))
                                    })
                                    .when(fks[i], |el| {
                                        el.child(icon(
                                            AppIcon::RiLink,
                                            12.0,
                                            hsla(crate::theme::palette::FK),
                                        ))
                                    }),
                            )
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(GridEvent::Sort(column.clone()))
                            }))
                            // TR-06: `.sortIcon { transition: opacity 0.1s }`, shown on header
                            // hover.
                            .hover_fade(SORT_FADE, easing::ease, move |h, d| {
                                let rest = if sorted.is_some() { 0.9 } else { 0.0 };
                                d.child(
                                    v_flex()
                                        .h(r(10.0))
                                        .justify_center()
                                        .opacity(rest + (0.6 - rest) * h)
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
                            })
                    }),
            );

        let body: AnyElement = if rows == 0 {
            div()
                .w(r(total_width))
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
            .w(r(total_width))
            .flex_1()
            .track_scroll(&self.list)
            .into_any_element()
        };

        div()
            .id("grid")
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .key_context(crate::keymap::context::GRID)
            .on_action(cx.listener(|this, _: &popup::Cancel, window, cx| this.cancel(window, cx)))
            .on_action(cx.listener(|this, _: &grid::CopySelection, window, cx| {
                if !this.editing(cx) {
                    this.copy_selection(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &grid::Paste, _, cx| {
                if !this.editing(cx) {
                    this.paste(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &grid::EditCell, window, cx| {
                this.edit_selected_cell(window, cx)
            }))
            .on_action(cx.listener(|this, _: &grid::MoveUp, _, cx| this.step(Move::Up, false, cx)))
            .on_action(
                cx.listener(|this, _: &grid::MoveDown, _, cx| this.step(Move::Down, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::MoveLeft, _, cx| this.step(Move::Left, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::MoveRight, _, cx| this.step(Move::Right, false, cx)),
            )
            .on_action(cx.listener(|this, _: &grid::JumpUp, _, cx| this.step(Move::Up, true, cx)))
            .on_action(
                cx.listener(|this, _: &grid::JumpDown, _, cx| this.step(Move::Down, true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::JumpLeft, _, cx| this.step(Move::Left, true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::JumpRight, _, cx| this.step(Move::Right, true, cx)),
            )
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
                            .w(r(total_width))
                            .child(header)
                            .child(body),
                    ),
            )
            .children(self.editor_overlay(&t, unit, window, cx))
    }

    /// The floating editor, two columns wide and three rows tall, kept inside the grid.
    fn editor_overlay(
        &self,
        t: &crate::theme::Tokens,
        unit: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.editor.as_ref()?;
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(editor.opened)
            .as_secs_f32();
        let (appear, scale) = if cx.reduce_motion() {
            (1.0, 1.0)
        } else {
            model::pop_in(elapsed)
        };
        if appear < 1.0 {
            window.request_animation_frame();
        }
        let t = *t;
        let cell_w = self.widths.get(editor.col).copied().unwrap_or(120.0);
        let left_of_cell: f32 = CHECK_WIDTH
            + self
                .widths
                .iter()
                .enumerate()
                .take(editor.col)
                .filter(|(i, _)| self.is_visible(*i))
                .map(|(_, w)| w)
                .sum::<f32>();
        // Widths are CSS px laid out as rems; scroll offsets and bounds are window pixels, which
        // differ from CSS px by the interface zoom.
        let scroll_x = f32::from(self.h_scroll.offset().x) / unit;
        let scroll_y = f32::from(self.list.0.borrow().base_handle.offset().y) / unit;
        let view = self.h_scroll.bounds().size;
        let (view_w, view_h) = (f32::from(view.width) / unit, f32::from(view.height) / unit);
        let cell_left = left_of_cell + scroll_x;
        let cell_top = ROW_HEIGHT + editor.row as f32 * ROW_HEIGHT + scroll_y;
        let width = (cell_w * 2.0).max(280.0).min((view_w - 16.0).max(120.0));
        let height = (ROW_HEIGHT * 3.0)
            .max(96.0)
            .min((view_h - 16.0 - 28.0).max(60.0));
        let left = cell_left.min(view_w - 8.0 - width).max(8.0);
        let top = cell_top.min(view_h - 8.0 - height - 28.0).max(8.0);
        // `scale(0.98)` about the centre: GPUI cannot scale a box, so it is drawn that much
        // smaller and centred on where it ends up.
        let (full_w, full_h) = (width, height + 28.0);
        let left = left + full_w * (1.0 - scale) / 2.0;
        let top = top + full_h * (1.0 - scale) / 2.0;
        let (width, height) = (width * scale, full_h * scale - 28.0);
        let value = editor.text.read(cx).value().to_string();
        let lines = value.split('\n').count();
        let count = format!(
            "{}{} chars",
            if lines > 1 {
                format!("{lines} lines · ")
            } else {
                String::new()
            },
            group(value.chars().count())
        );
        let key = |label: &'static str| {
            div()
                .mr(r(3.0))
                .px(r(4.0))
                .text_size(r(10.88))
                .text_color(hsla(t.text_primary))
                .bg(hsla(t.bg_tertiary))
                .border_1()
                .border_color(hsla(t.border_color))
                .rounded(r(3.0))
                .child(label)
        };
        let hint = |keys: Vec<&'static str>, text: &'static str| {
            h_flex()
                .flex_none()
                .items_center()
                .children(keys.into_iter().map(key))
                .child(text)
        };
        Some(
            div()
                .id("cell-editor")
                .absolute()
                .left(r(left))
                .top(r(top))
                .w(r(width))
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(hsla(t.bg_primary))
                .border_2()
                .border_color(hsla(t.accent_primary))
                .rounded(r(8.0))
                .opacity(appear)
                .shadow(vec![BoxShadow {
                    color: hsla(Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 71,
                    }),
                    offset: point(px(0.0), px(14.0)),
                    blur_radius: px(36.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .occlude()
                .child(
                    div()
                        .h(r(height))
                        .px(r(4.0))
                        .py(r(4.0))
                        .text_size(r(13.12))
                        .child(
                            Textarea::new(&editor.text)
                                .appearance(false)
                                .bordered(false)
                                .h(relative(1.0)),
                        ),
                )
                .child(
                    h_flex()
                        .h(r(28.0))
                        .flex_none()
                        .px(r(10.0))
                        .gap(r(12.0))
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(r(11.52))
                        .text_color(hsla(t.text_secondary))
                        .bg(hsla(t.bg_secondary))
                        .border_t_1()
                        .border_color(hsla(t.border_color))
                        // The hints give way when the editor is narrow; the count never does.
                        .child(
                            h_flex()
                                .id("cell-editor-hints")
                                .flex_1()
                                .min_w_0()
                                .gap(r(12.0))
                                .overflow_hidden()
                                .child(hint(vec![KEYS.enter], "save"))
                                .child(hint(vec![KEYS.shift, KEYS.enter], "new line"))
                                .child(hint(vec![KEYS.escape], "cancel")),
                        )
                        .child(div().id("cell-editor-count").flex_none().child(count)),
                )
                .into_any_element(),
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
        let row_mark = self.marks.rows.get(&row).copied();
        let flash = self.flash.filter(|(r, _)| *r == row).map(|(_, started)| {
            let f = (started.elapsed().as_secs_f32() / FLASH.as_secs_f32()).clamp(0.0, 1.0);
            0.4 * (1.0 - crate::ui::easing::ease_out(f))
        });
        let editing = self.editing_cell();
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
            .children(
                values
                    .iter()
                    .enumerate()
                    .filter(|(col, _)| self.is_visible(*col))
                    .map(|(col, value)| {
                        let selected = self.cells.contains(row, col);
                        let active = self.cells.is_active(row, col);
                        let null = model::is_null(value);
                        let border = hsla(t.border_color.with_alpha(0.7));
                        let updated = self.marks.updated.contains(&(row, col));
                        let being_edited = editing == Some(Cell { row, col });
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
                                el.group_hover("row", move |s| {
                                    s.bg(hsla(t.bg_tertiary.with_alpha(0.45)))
                                })
                            })
                            .when(row_mark == Some(RowMark::Deleted), |el| {
                                el.bg(hsla(crate::theme::palette::GRID_DELETED))
                            })
                            .when(row_mark == Some(RowMark::Inserted), |el| {
                                el.bg(hsla(crate::theme::palette::GRID_INSERTED))
                            })
                            .when(updated, |el| {
                                el.bg(hsla(crate::theme::palette::GRID_UPDATED))
                            })
                            .when_some(flash, |el, alpha| {
                                el.bg(hsla(Color {
                                    r: 245,
                                    g: 158,
                                    b: 11,
                                    a: (alpha * 255.0) as u8,
                                }))
                            })
                            .when(selected, |el| {
                                el.bg(hsla(t.accent_primary.with_alpha(0.16)))
                            })
                            .when(active, |el| el.border_2().border_color(accent))
                            .child(if being_edited {
                                String::new()
                            } else {
                                model::display(value).to_string()
                            })
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                if event.click_count() >= 2 {
                                    this.start_edit(Cell { row, col }, window, cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.cell_menu(Cell { row, col }, window, event.position, cx);
                                }),
                            )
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
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                this.enter_cell(Cell { row, col }, cx)
                            }))
                    }),
            )
            .into_any_element()
    }
}

fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn checkbox(
    t: &crate::theme::Tokens,
    checked: bool,
    indeterminate: bool,
) -> impl IntoElement {
    use crate::ui::form::{native_checkbox, Check};
    let state = if indeterminate {
        Check::Mixed
    } else {
        Check::from(checked)
    };
    native_checkbox(t, state, 14.0)
}

/// TR-06: the header sort arrows fade in over 0.1 s.
const SORT_FADE: std::time::Duration = std::time::Duration::from_millis(100);
