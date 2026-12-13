//! What the changelog panel lists (port of `ChangelogSidebar.tsx`'s data handling), free of GPUI.

use std::collections::BTreeSet;

use super::changes::{Change, ChangeSet, NULL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Update,
    Insert,
    Delete,
    /// A column added in the table designer (edit mode).
    AddColumn,
    /// A column dropped in the table designer (edit mode).
    DropColumn,
}

impl Kind {
    pub fn is_schema(self) -> bool {
        matches!(self, Kind::AddColumn | Kind::DropColumn)
    }

    pub fn badge(self) -> &'static str {
        match self {
            Kind::Update => "U",
            Kind::Insert => "I",
            Kind::Delete => "D",
            Kind::AddColumn => "+C",
            Kind::DropColumn => "-C",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Position in the tab's pending list (what confirm / discard / undo address).
    pub index: usize,
    pub kind: Kind,
    /// Zero-based grid row; shown as "Row n".
    pub row: usize,
    pub column: Option<String>,
    pub old: Option<String>,
    pub new: Option<String>,
    /// The "SQL" view text for the change.
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub tab_id: String,
    pub table: String,
    pub items: Vec<Item>,
}

/// Rows of one tab for the panel. `loaded` is the number of loaded rows (inserted rows are
/// numbered after them).
pub fn items(table: &str, set: &ChangeSet, loaded: usize) -> Vec<Item> {
    let mut inserted = 0;
    set.changes()
        .iter()
        .enumerate()
        .map(|(index, change)| match change {
            Change::Update {
                row,
                column,
                old,
                new,
                ..
            } => Item {
                index,
                kind: Kind::Update,
                row: *row,
                column: Some(column.clone()),
                old: Some(old.clone()),
                new: Some(new.clone().unwrap_or_else(|| NULL.to_string())),
                // The React panel shows this approximation, not the SQL that will run.
                sql: format!(
                    "UPDATE {table} SET {column} = {} ...",
                    new.as_deref().unwrap_or("null")
                ),
            },
            Change::Insert { .. } => {
                let row = loaded + inserted;
                inserted += 1;
                Item {
                    index,
                    kind: Kind::Insert,
                    row,
                    column: None,
                    old: None,
                    new: None,
                    sql: "-- No SQL generated".into(),
                }
            }
            Change::Delete { row, .. } => Item {
                index,
                kind: Kind::Delete,
                row: *row,
                column: None,
                old: None,
                new: None,
                sql: "DELETE...".into(),
            },
        })
        .collect()
}

/// Rows of a designer tab's pending `ALTER TABLE`s.
pub fn schema_items(changes: &[dbplus_core::features::table_creator::SchemaChange]) -> Vec<Item> {
    use dbplus_core::features::table_creator::SchemaChangeKind;
    changes
        .iter()
        .enumerate()
        .map(|(index, change)| Item {
            index,
            kind: match change.kind {
                SchemaChangeKind::AddColumn => Kind::AddColumn,
                SchemaChangeKind::DropColumn => Kind::DropColumn,
            },
            row: 0,
            column: Some(change.column.clone()),
            old: None,
            new: None,
            sql: change.sql.clone(),
        })
        .collect()
}

/// `Confirm` or `Confirm (3)`.
pub fn action_label(verb: &str, selected: usize) -> String {
    if selected > 0 {
        format!("{verb} ({selected})")
    } else {
        verb.to_string()
    }
}

/// The selection grouped by tab, indices ascending.
pub fn selected_by_tab(selected: &BTreeSet<(String, usize)>) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for (tab, index) in selected {
        match out.last_mut() {
            Some((last, indices)) if last == tab => indices.push(*index),
            _ => out.push((tab.clone(), vec![*index])),
        }
    }
    out
}

/// "Are you sure you want to apply N pending changes?"
pub fn confirm_message(count: usize) -> String {
    format!("Are you sure you want to apply {count} pending changes?")
}

pub fn discard_message(count: usize) -> String {
    format!("Are you sure you want to discard ALL {count} pending changes? This action cannot be undone.")
}

/// One line of the error summary ("Update "name" in "users" (row 2)").
pub fn describe(change: &Change, table: &str) -> String {
    match change {
        Change::Insert { .. } => format!("Insert row in \"{table}\""),
        Change::Update { column, row, .. } => {
            format!("Update \"{column}\" in \"{table}\" (row {})", row + 1)
        }
        Change::Delete { row, .. } => format!("Delete row {} from \"{table}\"", row + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbplus_core::models::ColumnSchema;

    fn set() -> (ChangeSet, Vec<String>, Vec<Vec<String>>, Vec<ColumnSchema>) {
        let columns: Vec<String> = vec!["id".into(), "name".into()];
        let rows = vec![
            vec!["1".into(), "ann".into()],
            vec!["2".into(), "bob".into()],
        ];
        let schema = vec![
            ColumnSchema {
                name: "id".into(),
                is_primary_key: true,
                ..Default::default()
            },
            ColumnSchema {
                name: "name".into(),
                ..Default::default()
            },
        ];
        (ChangeSet::default(), columns, rows, schema)
    }

    #[test]
    fn items_describe_each_change_like_the_react_panel() {
        let (mut s, c, r, sc) = set();
        s.edit_cell(0, "name", Some("anna".into()), &c, &r, &sc);
        s.insert_row(2, 2);
        s.delete_rows(&[1], &c, &r, &sc);
        let list = items("users", &s, 2);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].kind.badge(), "U");
        assert_eq!(list[0].old.as_deref(), Some("ann"));
        assert_eq!(list[0].new.as_deref(), Some("anna"));
        assert_eq!(list[0].sql, "UPDATE users SET name = anna ...");
        assert_eq!((list[1].kind, list[1].row), (Kind::Insert, 2));
        assert_eq!(list[1].sql, "-- No SQL generated");
        assert_eq!((list[2].kind, list[2].row), (Kind::Delete, 1));
        assert_eq!(list[2].sql, "DELETE...");
    }

    #[test]
    fn labels_and_selection_grouping() {
        assert_eq!(action_label("Confirm", 0), "Confirm");
        assert_eq!(action_label("Discard", 3), "Discard (3)");
        let picked: BTreeSet<(String, usize)> = [("a", 2), ("a", 0), ("b", 1)]
            .iter()
            .map(|(t, i)| (t.to_string(), *i))
            .collect();
        assert_eq!(
            selected_by_tab(&picked),
            vec![("a".to_string(), vec![0, 2]), ("b".to_string(), vec![1])]
        );
    }

    #[test]
    fn error_lines_name_the_change() {
        let (mut s, c, r, sc) = set();
        s.edit_cell(1, "name", Some("x".into()), &c, &r, &sc);
        s.delete_rows(&[0], &c, &r, &sc);
        let l = s.changes();
        assert_eq!(
            describe(&l[0], "users"),
            "Update \"name\" in \"users\" (row 2)"
        );
        assert_eq!(describe(&l[1], "users"), "Delete row 1 from \"users\"");
    }
}
