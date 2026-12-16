//! Pending edits of one table tab, free of GPUI.
//!
//! Edits are queued, shown in the grid, previewed and applied in one batch. Rows are addressed by
//! their index on the loaded page; inserted rows sit after the loaded rows (`index >= loaded`).

use dbplus_core::features::engines::Engine;
use std::collections::HashMap;

use dbplus_core::models::ColumnSchema;
use dbplus_core::ops::crud::{BatchChange, CellUpdate, RowIdentifier};

/// A value as the grid shows it: `NULL` stands for SQL NULL.
pub const NULL: &str = "NULL";

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Update {
        row: usize,
        column: String,
        old: String,
        new: Option<String>,
        row_data: Vec<String>,
        identifier: RowIdentifier,
    },
    Insert {
        values: Vec<String>,
    },
    Delete {
        row: usize,
        row_data: Vec<String>,
        identifier: RowIdentifier,
    },
}

impl Change {
    pub fn kind(&self) -> &'static str {
        match self {
            Change::Update { .. } => "UPDATE",
            Change::Insert { .. } => "INSERT",
            Change::Delete { .. } => "DELETE",
        }
    }
}

/// How the grid marks a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMark {
    Inserted,
    Deleted,
}

/// Spelling of a cell value for comparison and for the database (`None` = NULL).
fn as_value(shown: &str) -> Option<String> {
    (shown != NULL).then(|| shown.to_string())
}

#[derive(Clone, Debug, Default)]
pub struct ChangeSet {
    changes: Vec<Change>,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn clear(&mut self) {
        self.changes.clear();
    }

    fn inserts(&self) -> impl Iterator<Item = (usize, &Change)> {
        self.changes
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c, Change::Insert { .. }))
    }

    pub fn insert_count(&self) -> usize {
        self.inserts().count()
    }

    /// Rows the grid shows: the loaded ones plus the inserted ones.
    pub fn display_rows(&self, loaded: usize) -> usize {
        loaded + self.insert_count()
    }

    /// Queues an empty row; returns its row index.
    pub fn insert_row(&mut self, columns: usize, loaded: usize) -> usize {
        let index = loaded + self.insert_count();
        self.changes.push(Change::Insert {
            values: vec![String::new(); columns],
        });
        index
    }

    /// The text shown in a cell: its pending value, else the loaded one.
    pub fn cell<'a>(
        &'a self,
        loaded_rows: &'a [Vec<String>],
        row: usize,
        col: usize,
        column: &str,
    ) -> Option<&'a str> {
        if row >= loaded_rows.len() {
            return self
                .inserts()
                .nth(row - loaded_rows.len())
                .and_then(|(_, c)| match c {
                    Change::Insert { values } => values.get(col).map(String::as_str),
                    _ => None,
                });
        }
        for change in &self.changes {
            if let Change::Update {
                row: r,
                column: c,
                new,
                ..
            } = change
            {
                if *r == row && c == column {
                    return Some(new.as_deref().unwrap_or(NULL));
                }
            }
        }
        loaded_rows
            .get(row)
            .and_then(|r| r.get(col))
            .map(String::as_str)
    }

    /// Whether the cell has a pending update.
    pub fn is_updated(&self, row: usize, column: &str) -> bool {
        self.changes.iter().any(|c| {
            matches!(c, Change::Update { row: r, column: col, .. } if *r == row && col == column)
        })
    }

    pub fn mark(&self, row: usize, loaded: usize) -> Option<RowMark> {
        if row >= loaded {
            return (row - loaded < self.insert_count()).then_some(RowMark::Inserted);
        }
        self.changes
            .iter()
            .any(|c| matches!(c, Change::Delete { row: r, .. } if *r == row))
            .then_some(RowMark::Deleted)
    }

    /// Edits one cell. A value equal to the loaded one removes the pending update. Returns whether
    /// anything changed.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_cell(
        &mut self,
        row: usize,
        column: &str,
        value: Option<String>,
        columns: &[String],
        loaded_rows: &[Vec<String>],
        schema: &[ColumnSchema],
    ) -> bool {
        let column = column.trim();
        let Some(col) = columns.iter().position(|c| c.trim() == column) else {
            return false;
        };
        if row >= loaded_rows.len() {
            let offset = row - loaded_rows.len();
            let Some(index) = self.inserts().nth(offset).map(|(i, _)| i) else {
                return false;
            };
            if let Change::Insert { values } = &mut self.changes[index] {
                if col < values.len() {
                    values[col] = value.unwrap_or_default();
                    return true;
                }
            }
            return false;
        }
        let loaded = &loaded_rows[row];
        let old = loaded.get(col).cloned().unwrap_or_default();
        let existing = self.changes.iter().position(
            |c| matches!(c, Change::Update { row: r, column: cc, .. } if *r == row && cc == column),
        );
        let same = as_value(&old) == value;
        match (existing, same) {
            (None, true) => false,
            (Some(i), true) => {
                self.changes.remove(i);
                true
            }
            (Some(i), false) => {
                if let Change::Update { new, .. } = &mut self.changes[i] {
                    *new = value;
                }
                true
            }
            (None, false) => {
                self.changes.push(Change::Update {
                    row,
                    column: column.to_string(),
                    old,
                    new: value,
                    row_data: loaded.clone(),
                    identifier: dbplus_core::features::row_identifier::get_row_identifier(
                        loaded, columns, schema,
                    ),
                });
                true
            }
        }
    }

    /// Queues deletes for loaded rows and drops inserted rows outright. Rows already queued for
    /// deletion are skipped. Returns the loaded-row indices that were queued.
    pub fn delete_rows(
        &mut self,
        indices: &[usize],
        columns: &[String],
        loaded_rows: &[Vec<String>],
        schema: &[ColumnSchema],
    ) -> Vec<usize> {
        let loaded = loaded_rows.len();
        let mut drop_offsets: Vec<usize> = indices
            .iter()
            .filter(|i| **i >= loaded)
            .map(|i| i - loaded)
            .collect();
        drop_offsets.sort_unstable();
        drop_offsets.dedup();
        let doomed: Vec<usize> = drop_offsets
            .iter()
            .filter_map(|o| self.inserts().nth(*o).map(|(i, _)| i))
            .collect();
        let mut queued = Vec::new();
        for &row in indices.iter().filter(|i| **i < loaded) {
            let already = self
                .changes
                .iter()
                .any(|c| matches!(c, Change::Delete { row: r, .. } if *r == row));
            if already || queued.contains(&row) {
                continue;
            }
            queued.push(row);
        }
        let mut index = 0;
        self.changes.retain(|_| {
            let keep = !doomed.contains(&index);
            index += 1;
            keep
        });
        for row in &queued {
            let data = loaded_rows[*row].clone();
            self.changes.push(Change::Delete {
                row: *row,
                identifier: dbplus_core::features::row_identifier::get_row_identifier(
                    &data, columns, schema,
                ),
                row_data: data,
            });
        }
        queued
    }

    /// Removes one change (revert / restore row).
    pub fn revert(&mut self, index: usize) {
        if index < self.changes.len() {
            self.changes.remove(index);
        }
    }

    /// Restores a row queued for deletion.
    pub fn restore_row(&mut self, row: usize) {
        self.changes
            .retain(|c| !matches!(c, Change::Delete { row: r, .. } if *r == row));
    }

    /// Removes the changes at `indices` (confirmed or discarded).
    pub fn remove(&mut self, indices: &[usize]) {
        let mut position = 0;
        self.changes.retain(|_| {
            let keep = !indices.contains(&position);
            position += 1;
            keep
        });
    }

    /// The batch for the changes at `indices` (all when `None`). Empty inserted values become NULL.
    pub fn batch(
        &self,
        table: &str,
        columns: &[String],
        indices: Option<&[usize]>,
    ) -> Vec<BatchChange> {
        self.changes
            .iter()
            .enumerate()
            .filter(|(i, _)| indices.is_none_or(|set| set.contains(i)))
            .map(|(_, change)| match change {
                Change::Update {
                    column,
                    new,
                    identifier,
                    ..
                } => BatchChange {
                    operation: "UPDATE".into(),
                    table_name: table.to_string(),
                    identifier: Some(identifier.clone()),
                    updates: Some(vec![CellUpdate {
                        column: column.trim().to_string(),
                        value: new.clone(),
                    }]),
                    insert_values: None,
                },
                Change::Delete { identifier, .. } => BatchChange {
                    operation: "DELETE".into(),
                    table_name: table.to_string(),
                    identifier: Some(identifier.clone()),
                    updates: None,
                    insert_values: None,
                },
                Change::Insert { values } => {
                    let map: HashMap<String, Option<String>> = columns
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let v = values.get(i).cloned().unwrap_or_default();
                            (c.trim().to_string(), (!v.is_empty()).then_some(v))
                        })
                        .collect();
                    BatchChange {
                        operation: "INSERT".into(),
                        table_name: table.to_string(),
                        identifier: None,
                        updates: None,
                        insert_values: Some(map),
                    }
                }
            })
            .collect()
    }
}

/// A MySQL string literal: backslashes, quotes and NUL are escaped, so no value can end the
/// literal.
pub fn mysql_literal(value: Option<&str>) -> String {
    match value {
        None => "NULL".into(),
        Some(text) => {
            let mut out = String::with_capacity(text.len() + 2);
            out.push('\'');
            for c in text.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\'' => out.push_str("''"),
                    '\0' => out.push_str("\\0"),
                    other => out.push(other),
                }
            }
            out.push('\'');
            out
        }
    }
}

fn mysql_where(identifier: &RowIdentifier) -> String {
    identifier
        .columns
        .iter()
        .zip(&identifier.values)
        .map(|(column, value)| match value {
            Some(v) => format!(
                "{} = {}",
                dbplus_core::utils::escape_identifier(column, Engine::Mysql),
                mysql_literal(Some(v))
            ),
            None => format!(
                "{} IS NULL",
                dbplus_core::utils::escape_identifier(column, Engine::Mysql)
            ),
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

impl Change {
    /// The change as one literal MySQL statement, for the foreign-key-checks-disabled retry.
    /// `None` when the row cannot be identified safely.
    pub fn mysql_statement(&self, table: &str, columns: &[String]) -> Option<String> {
        let table = dbplus_core::utils::escape_identifier(table, Engine::Mysql);
        match self {
            Change::Update {
                column,
                new,
                identifier,
                ..
            } => {
                if identifier.columns.is_empty() {
                    return None;
                }
                Some(format!(
                    "UPDATE {table} SET {} = {} WHERE {}",
                    dbplus_core::utils::escape_identifier(column.trim(), Engine::Mysql),
                    mysql_literal(new.as_deref()),
                    mysql_where(identifier)
                ))
            }
            Change::Delete { identifier, .. } => {
                if identifier.columns.is_empty() {
                    return None;
                }
                Some(format!(
                    "DELETE FROM {table} WHERE {}",
                    mysql_where(identifier)
                ))
            }
            Change::Insert { values } => {
                let filled: Vec<(&String, &String)> = columns
                    .iter()
                    .zip(values)
                    .filter(|(_, v)| !v.is_empty())
                    .collect();
                if filled.is_empty() {
                    return Some(format!("INSERT INTO {table} () VALUES ()"));
                }
                Some(format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    filled
                        .iter()
                        .map(|(c, _)| dbplus_core::utils::escape_identifier(
                            c.trim(),
                            Engine::Mysql
                        ))
                        .collect::<Vec<_>>()
                        .join(", "),
                    filled
                        .iter()
                        .map(|(_, v)| mysql_literal(Some(v)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        }
    }
}

/// Whether a failure looks like a foreign-key violation (offers the FK-disabled retry).
pub fn is_foreign_key_error(message: &str) -> bool {
    let m = message.to_lowercase();
    [
        "foreign key",
        "fk_",
        "constraint",
        "violates",
        "referenced",
        "references",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Vec<ColumnSchema> {
        ["id", "name"]
            .iter()
            .map(|n| ColumnSchema {
                name: (*n).into(),
                is_primary_key: *n == "id",
                ..Default::default()
            })
            .collect()
    }
    fn cols() -> Vec<String> {
        vec!["id".into(), "name".into()]
    }
    fn rows() -> Vec<Vec<String>> {
        vec![
            vec!["1".into(), "ann".into()],
            vec!["2".into(), "bob".into()],
        ]
    }

    #[test]
    fn editing_a_cell_queues_an_update_and_editing_it_back_removes_it() {
        let mut set = ChangeSet::default();
        assert!(!set.edit_cell(0, "name", Some("ann".into()), &cols(), &rows(), &schema()));
        assert!(set.edit_cell(0, "name", Some("anna".into()), &cols(), &rows(), &schema()));
        assert!(set.is_updated(0, "name"));
        assert_eq!(set.cell(&rows(), 0, 1, "name"), Some("anna"));
        assert!(set.edit_cell(0, "name", Some("anne".into()), &cols(), &rows(), &schema()));
        assert_eq!(set.len(), 1, "a second edit replaces the first");
        assert!(set.edit_cell(0, "name", Some("ann".into()), &cols(), &rows(), &schema()));
        assert!(set.is_empty());
    }

    #[test]
    fn updates_identify_the_row_by_primary_key() {
        let mut set = ChangeSet::default();
        set.edit_cell(1, "name", None, &cols(), &rows(), &schema());
        let batch = set.batch("users", &cols(), None);
        assert_eq!(batch.len(), 1);
        let id = batch[0].identifier.as_ref().unwrap();
        assert_eq!(id.columns, vec!["id"]);
        assert_eq!(id.values, vec![Some("2".to_string())]);
        assert_eq!(batch[0].updates.as_ref().unwrap()[0].value, None);
        assert_eq!(set.cell(&rows(), 1, 1, "name"), Some(NULL));
    }

    #[test]
    fn inserted_rows_follow_the_loaded_rows_and_blank_values_become_null() {
        let mut set = ChangeSet::default();
        let index = set.insert_row(2, 2);
        assert_eq!(index, 2);
        assert_eq!(set.mark(2, 2), Some(RowMark::Inserted));
        assert_eq!(set.display_rows(2), 3);
        set.edit_cell(2, "name", Some("cy".into()), &cols(), &rows(), &schema());
        let batch = set.batch("users", &cols(), None);
        let values = batch[0].insert_values.as_ref().unwrap();
        assert_eq!(values["name"], Some("cy".into()));
        assert_eq!(values["id"], None);
    }

    #[test]
    fn deleting_queues_loaded_rows_once_and_drops_inserted_rows() {
        let mut set = ChangeSet::default();
        set.insert_row(2, 2);
        let queued = set.delete_rows(&[0, 0, 2], &cols(), &rows(), &schema());
        assert_eq!(queued, vec![0]);
        assert_eq!(
            set.insert_count(),
            0,
            "the inserted row is dropped, not queued"
        );
        assert_eq!(set.mark(0, 2), Some(RowMark::Deleted));
        assert!(set
            .delete_rows(&[0], &cols(), &rows(), &schema())
            .is_empty());
        set.restore_row(0);
        assert!(set.is_empty());
    }

    #[test]
    fn a_subset_can_be_batched_and_removed() {
        let mut set = ChangeSet::default();
        set.edit_cell(0, "name", Some("x".into()), &cols(), &rows(), &schema());
        set.delete_rows(&[1], &cols(), &rows(), &schema());
        assert_eq!(set.batch("users", &cols(), Some(&[1])).len(), 1);
        assert_eq!(
            set.batch("users", &cols(), Some(&[1]))[0].operation,
            "DELETE"
        );
        set.remove(&[1]);
        assert_eq!(set.len(), 1);
        assert_eq!(set.changes()[0].kind(), "UPDATE");
    }

    #[test]
    fn retry_statements_quote_every_value() {
        assert_eq!(mysql_literal(Some("a'b\\c")), "'a''b\\\\c'");
        assert_eq!(mysql_literal(None), "NULL");
        let mut set = ChangeSet::default();
        set.edit_cell(
            0,
            "name",
            Some("x' OR 1=1 -- ".into()),
            &cols(),
            &rows(),
            &schema(),
        );
        set.delete_rows(&[1], &cols(), &rows(), &schema());
        let sql: Vec<String> = set
            .changes()
            .iter()
            .filter_map(|c| c.mysql_statement("us`ers", &cols()))
            .collect();
        assert_eq!(
            sql[0],
            "UPDATE `us``ers` SET `name` = 'x'' OR 1=1 -- ' WHERE `id` = '1'"
        );
        assert_eq!(sql[1], "DELETE FROM `us``ers` WHERE `id` = '2'");
        for statement in &sql {
            dbplus_core::ops::crud::validate_retry_statements(std::slice::from_ref(statement))
                .expect("one statement");
        }
    }

    #[test]
    fn foreign_key_failures_are_recognised() {
        assert!(is_foreign_key_error(
            "Cannot delete: a foreign key constraint fails"
        ));
        assert!(!is_foreign_key_error("syntax error"));
    }
}
