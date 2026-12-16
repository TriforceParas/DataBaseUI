//! Cell and row selection, clipboard text and column sizing of the data grid (port of the logic
//! in `DataGrid.tsx` and `sensitiveData.ts`), free of GPUI.

use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
}

/// Selected cells plus the drag anchor and the "active" (last selected) cell.
#[derive(Default, Debug, Clone)]
pub struct CellSelection {
    cells: BTreeSet<(usize, usize)>,
    anchor: Option<Cell>,
    last: Option<Cell>,
}

impl CellSelection {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn contains(&self, row: usize, col: usize) -> bool {
        self.cells.contains(&(row, col))
    }

    pub fn is_active(&self, row: usize, col: usize) -> bool {
        self.last == Some(Cell { row, col }) && self.contains(row, col)
    }

    pub fn last(&self) -> Option<Cell> {
        self.last
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Mouse down: a plain click selects one cell; Ctrl toggles it in the existing selection.
    pub fn press(&mut self, cell: Cell, ctrl: bool) {
        self.anchor = Some(cell);
        self.last = Some(cell);
        if ctrl {
            if !self.cells.remove(&(cell.row, cell.col)) {
                self.cells.insert((cell.row, cell.col));
            }
        } else {
            self.cells.clear();
            self.cells.insert((cell.row, cell.col));
        }
    }

    fn select_range(&mut self, a: Cell, b: Cell) {
        self.cells.clear();
        for row in a.row.min(b.row)..=a.row.max(b.row) {
            for col in a.col.min(b.col)..=a.col.max(b.col) {
                self.cells.insert((row, col));
            }
        }
    }

    /// Dragging over cells selects the rectangle from the anchor.
    pub fn drag_to(&mut self, cell: Cell) {
        if let Some(anchor) = self.anchor {
            self.select_range(anchor, cell);
            self.last = Some(cell);
        }
    }

    /// Arrow keys: move the active cell; with Ctrl the selection extends from the anchor.
    pub fn step(&mut self, direction: Move, ctrl: bool, rows: usize, cols: usize) -> bool {
        self.step_visible(direction, ctrl, rows, cols, |_| true)
    }

    /// `step` that jumps over hidden columns; at the last visible column it stays put.
    pub fn step_visible(
        &mut self,
        direction: Move,
        ctrl: bool,
        rows: usize,
        cols: usize,
        visible: impl Fn(usize) -> bool,
    ) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        if self.cells.is_empty() || rows == 0 || cols == 0 {
            return false;
        }
        let mut next = last;
        match direction {
            Move::Up => next.row = next.row.saturating_sub(1),
            Move::Down => next.row = (next.row + 1).min(rows - 1),
            Move::Left => {
                if let Some(col) = (0..last.col).rev().find(|c| visible(*c)) {
                    next.col = col;
                }
            }
            Move::Right => {
                if let Some(col) = (last.col + 1..cols).find(|c| visible(*c)) {
                    next.col = col;
                }
            }
        }
        self.last = Some(next);
        if ctrl {
            let anchor = *self.anchor.get_or_insert(last);
            self.select_range(anchor, next);
        } else {
            self.cells.clear();
            self.cells.insert((next.row, next.col));
            self.anchor = Some(next);
        }
        true
    }

    /// Tab-separated text of the selection's bounding box (unselected cells inside it are
    /// empty), as `getSelectedCellsData` builds it for Excel compatibility.
    pub fn tsv<S: AsRef<str>>(&self, rows: &[Vec<S>]) -> String {
        self.tsv_visible(rows, |_| true)
    }

    /// `tsv` leaving out hidden columns.
    pub fn tsv_visible<S: AsRef<str>>(
        &self,
        rows: &[Vec<S>],
        visible: impl Fn(usize) -> bool,
    ) -> String {
        let (Some(min_r), Some(max_r), Some(min_c), Some(max_c)) = (
            self.cells.iter().map(|c| c.0).min(),
            self.cells.iter().map(|c| c.0).max(),
            self.cells.iter().map(|c| c.1).min(),
            self.cells.iter().map(|c| c.1).max(),
        ) else {
            return String::new();
        };
        (min_r..=max_r)
            .map(|r| {
                (min_c..=max_c)
                    .filter(|c| visible(*c))
                    .map(|c| {
                        if self.cells.contains(&(r, c)) {
                            rows.get(r)
                                .and_then(|row| row.get(c))
                                .map(|v| v.as_ref().to_string())
                                .unwrap_or_default()
                        } else {
                            String::new()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Forgets cells in rows at or past `count` (the row list got shorter).
    pub fn retain_below(&mut self, count: usize) {
        self.cells.retain(|c| c.0 < count);
        if self.last.is_some_and(|c| c.row >= count) {
            self.last = None;
        }
        if self.anchor.is_some_and(|c| c.row >= count) {
            self.anchor = None;
        }
    }

    /// Distinct selected column indexes.
    pub fn columns(&self) -> Vec<usize> {
        let set: BTreeSet<usize> = self.cells.iter().map(|c| c.1).collect();
        set.into_iter().collect()
    }
}

/// Checked rows of the first column.
#[derive(Default, Debug, Clone)]
pub struct RowSelection(BTreeSet<usize>);

impl RowSelection {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, row: usize) -> bool {
        self.0.contains(&row)
    }

    pub fn toggle(&mut self, row: usize) {
        if !self.0.remove(&row) {
            self.0.insert(row);
        }
    }

    pub fn select_all(&mut self, rows: usize) {
        self.0 = (0..rows).collect();
    }

    /// Forgets rows at or past `count` (the row list got shorter).
    pub fn retain_below(&mut self, count: usize) {
        self.0.retain(|r| *r < count);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn indices(&self) -> Vec<usize> {
        self.0.iter().copied().collect()
    }

    pub fn all_selected(&self, rows: usize) -> bool {
        rows > 0 && self.0.len() == rows
    }

    pub fn indeterminate(&self, rows: usize) -> bool {
        !self.0.is_empty() && self.0.len() < rows
    }
}

/// Column names that likely hold sensitive data (copying them asks for confirmation).
pub fn sensitive_columns<'a>(columns: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    const GROUPS: [&[&str]; 5] = [
        &["password", "passwd", "pwd", "passphrase"],
        &[
            "secret",
            "token",
            "apikey",
            "api_key",
            "accesskey",
            "access_key",
            "privatekey",
            "private_key",
        ],
        &[
            "ssn",
            "socialsecurity",
            "social_security",
            "nationalid",
            "national_id",
            "taxid",
            "tax_id",
        ],
        &[
            "creditcard",
            "credit_card",
            "cardnumber",
            "card_number",
            "cvv",
            "cvc",
            "iban",
            "routingnumber",
            "routing_number",
            "bankaccount",
            "bank_account",
        ],
        &[
            "email",
            "phone",
            "mobile",
            "dateofbirth",
            "date_of_birth",
            "dob",
        ],
    ];
    columns
        .into_iter()
        .filter(|column| {
            let name = column.trim().to_lowercase();
            // `(^|_)word($|_)`: the word must be bounded by the string ends or underscores.
            GROUPS.iter().flat_map(|g| g.iter()).any(|word| {
                name.match_indices(word).any(|(start, _)| {
                    let end = start + word.len();
                    let before = start == 0 || name.as_bytes()[start - 1] == b'_';
                    let after = end == name.len() || name.as_bytes()[end] == b'_';
                    before && after
                })
            })
        })
        .map(str::to_string)
        .collect()
}

/// Pixel width of a column: the longest of the header and the first rows, 7.2 px per character
/// plus padding, within the grid's 80 to 320 px bounds (`.td` caps at 320).
pub fn column_width(header: &str, sample: impl Iterator<Item = usize>, has_icons: bool) -> f32 {
    let longest = sample
        .chain(std::iter::once(header.chars().count()))
        .max()
        .unwrap_or(0);
    (longest as f32 * 7.4 + 28.0 + if has_icons { 22.0 } else { 0.0 }).clamp(80.0, 320.0)
}

/// What a cell shows. The backend already renders NULL as `NULL`.
pub fn display(value: &str) -> &str {
    value
}

pub fn is_null(value: &str) -> bool {
    value == "NULL"
}

/// `(opacity, scale)` of the cell editor `elapsed` seconds after it opened: from 0 and 0.98 to 1
/// over 0.12 s ease-out (`cell-editor-in`, AN-10).
pub fn pop_in(elapsed: f32) -> (f32, f32) {
    let p = crate::ui::easing::ease_out((elapsed / 0.12).clamp(0.0, 1.0));
    (p, 0.98 + 0.02 * p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(row: usize, col: usize) -> Cell {
        Cell { row, col }
    }

    #[test]
    fn click_drag_and_ctrl_click_select_like_the_grid() {
        let mut s = CellSelection::default();
        s.press(c(1, 1), false);
        s.drag_to(c(2, 3));
        assert_eq!(s.len(), 6);
        assert!(s.contains(2, 2) && s.is_active(2, 3) && !s.contains(0, 0));
        s.press(c(0, 0), true);
        assert!(s.contains(0, 0) && s.contains(1, 1));
        s.press(c(0, 0), true);
        assert!(!s.contains(0, 0));
        s.press(c(5, 5), false);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn arrows_and_copy_skip_hidden_columns() {
        let mut s = CellSelection::default();
        s.press(c(0, 0), false);
        let visible = |col: usize| col != 1;
        assert!(s.step_visible(Move::Right, false, 2, 3, visible));
        assert_eq!(s.last(), Some(c(0, 2)));
        s.step_visible(Move::Right, false, 2, 3, visible);
        assert_eq!(s.last(), Some(c(0, 2)), "stays on the last visible column");
        s.step_visible(Move::Left, true, 2, 3, visible);
        assert_eq!(s.last(), Some(c(0, 0)));
        let rows = vec![vec!["a", "b", "c"], vec!["d", "e", "f"]];
        assert_eq!(s.tsv_visible(&rows, visible), "a\tc");
    }

    #[test]
    fn arrows_move_the_active_cell_and_ctrl_extends() {
        let mut s = CellSelection::default();
        assert!(!s.step(Move::Down, false, 3, 3));
        s.press(c(0, 0), false);
        assert!(s.step(Move::Down, false, 3, 3));
        assert!(s.is_active(1, 0) && s.len() == 1);
        s.step(Move::Right, true, 3, 3);
        s.step(Move::Down, true, 3, 3);
        assert_eq!(s.len(), 4, "rectangle from the anchor");
        s.step(Move::Down, false, 3, 3);
        s.step(Move::Down, false, 3, 3);
        assert!(s.is_active(2, 1), "clamped to the last row");
    }

    #[test]
    fn copy_builds_tab_separated_text_of_the_bounding_box() {
        let rows = vec![
            vec!["a", "b", "c"],
            vec!["d", "NULL", "f"],
            vec!["g", "h", "i"],
        ];
        let mut s = CellSelection::default();
        s.press(c(0, 0), false);
        s.press(c(1, 2), true);
        assert_eq!(s.tsv(&rows), "a\t\t\n\t\tf");
        s.press(c(0, 0), false);
        s.drag_to(c(1, 1));
        assert_eq!(s.tsv(&rows), "a\tb\nd\tNULL");
        assert_eq!(s.columns(), [0, 1]);
        assert_eq!(CellSelection::default().tsv(&rows), "");
    }

    #[test]
    fn row_checkboxes() {
        let mut r = RowSelection::default();
        assert!(!r.all_selected(0));
        r.toggle(1);
        assert!(r.indeterminate(3) && !r.all_selected(3));
        r.select_all(3);
        assert!(r.all_selected(3) && !r.indeterminate(3));
        r.toggle(0);
        assert_eq!(r.indices(), [1, 2]);
        r.clear();
        assert!(r.is_empty());
    }

    #[test]
    fn sensitive_columns_follow_the_patterns() {
        let cols = [
            "id",
            "user_email",
            "password_hash",
            "token",
            "emailaddress",
            "Phone",
            "secretary",
        ];
        assert_eq!(
            sensitive_columns(cols.iter().copied()),
            ["user_email", "password_hash", "token", "Phone"]
        );
    }

    #[test]
    fn column_widths_are_bounded() {
        assert_eq!(column_width("id", [1usize, 2].into_iter(), false), 80.0);
        assert_eq!(column_width("x", [500usize].into_iter(), false), 320.0);
        let w = column_width("created_at", [19usize].into_iter(), true);
        assert!(w > 80.0 && w < 320.0);
    }

    #[test]
    fn the_cell_editor_pops_in_over_120_ms() {
        assert_eq!(super::pop_in(0.0), (0.0, 0.98));
        let (o, s) = super::pop_in(0.06);
        assert!(
            o > 0.5 && o < 1.0 && s > 0.98 && s < 1.0,
            "ease-out is past half way"
        );
        assert_eq!(super::pop_in(0.12), (1.0, 1.0));
        assert_eq!(super::pop_in(5.0), (1.0, 1.0));
    }
}
