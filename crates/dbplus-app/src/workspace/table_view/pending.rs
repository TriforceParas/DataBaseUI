//! Pending grid changes: queueing edits, inserts and deletes, reverting, and the row display.

use super::*;

impl TableView {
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
    pub(super) fn refresh_display(&mut self, cx: &mut Context<Self>) {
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
    /// Whether a row can be inserted: the table's columns are known (a new row has one blank cell
    /// per column).
    pub fn can_insert(&self) -> bool {
        !self.loaded_columns.is_empty()
    }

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
}
