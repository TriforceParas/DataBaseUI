//! The data grid shared by table tabs and query results: sticky header with PK/FK icons and sort
//! arrows, row checkboxes, cell selection by click, drag and keys, and protected copy.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::scroll::Scrollbar;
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

mod editing;
mod rows;
mod selection;

use rows::*;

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

    /// Replaces the data and clears both selections. `keys` names the primary and foreign key
    /// columns shown with icons.
    /// How far the rows (y) and the columns (x) are scrolled, in window pixels (both zero or
    /// negative).
    #[doc(hidden)]
    pub fn scroll_offsets(&self) -> (f32, f32) {
        (
            f32::from(self.h_scroll.offset().x),
            f32::from(self.list.0.borrow().base_handle.offset().y),
        )
    }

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
