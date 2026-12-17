//! Sidebar data and rules, free of GPUI.

use dbplus_core::features::engines::Engine;
use std::collections::HashSet;

use dbplus_core::models::{Connection, Tag};
use dbplus_core::ops::sidebar::SidebarView;

/// The database a connection points at, as the sidebar and tags scope it: the file for SQLite.
pub fn current_database(connection: &Connection) -> Option<String> {
    if connection.engine() == Engine::Sqlite {
        Some(connection.host.clone())
    } else {
        connection.database_name.clone().filter(|d| !d.is_empty())
    }
}

/// Every table of the view, sorted (the A-Z list).
pub fn all_tables(view: &SidebarView) -> Vec<String> {
    let mut all: HashSet<&String> = HashSet::new();
    for group in &view.groups {
        all.extend(group.tables.iter());
    }
    all.extend(view.untagged.iter());
    let mut list: Vec<String> = all.into_iter().cloned().collect();
    list.sort();
    list
}

/// The tag a table belongs to, if any.
pub fn tag_of<'a>(view: &'a SidebarView, table: &str) -> Option<&'a Tag> {
    view.groups
        .iter()
        .find(|g| g.tables.iter().any(|t| t == table))
        .map(|g| &g.tag)
}

/// Saved queries matching the search text (case-insensitive name match).
pub fn filter_names<'a>(names: &'a [String], search: &str) -> Vec<&'a String> {
    if search.is_empty() {
        names.iter().collect()
    } else {
        let needle = search.to_lowercase();
        names
            .iter()
            .filter(|n| n.to_lowercase().contains(&needle))
            .collect()
    }
}

/// Moves `table` between tags in the local copy before the backend confirms (drag and drop).
/// `from`/`to` of `None` mean Untagged. Dropping on the same tag changes nothing.
pub fn move_table(view: &mut SidebarView, table: &str, from: Option<i64>, to: Option<i64>) {
    if from == to {
        return;
    }
    for group in &mut view.groups {
        if Some(group.tag.id) == from {
            group.tables.retain(|t| t != table);
        }
        if Some(group.tag.id) == to && !group.tables.iter().any(|t| t == table) {
            group.tables.push(table.to_string());
            group.tables.sort();
        }
    }
    if from.is_none() {
        view.untagged.retain(|t| t != table);
    }
    if to.is_none() && !view.untagged.iter().any(|t| t == table) {
        view.untagged.push(table.to_string());
        view.untagged.sort();
    }
}

/// Which collapsible sections are open. Tables and Untagged start open.
#[derive(Clone, Debug)]
pub struct Sections(HashSet<String>);

impl Default for Sections {
    fn default() -> Self {
        Self(["az-tables".to_string(), "tag-untagged".to_string()].into())
    }
}

impl Sections {
    pub fn is_open(&self, id: &str) -> bool {
        self.0.contains(id)
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.0.remove(id) {
            self.0.insert(id.to_string());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ViewMode {
    #[default]
    AZ,
    Tags,
}

/// Tag colour presets of the tag dialog.
pub const PRESET_COLORS: [&str; 11] = [
    "#ef4444", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#3b82f6", "#6366f1", "#a855f7",
    "#ec4899", "#cbd5e1", "#0f172a",
];

/// Colours whose check mark is drawn black for contrast.
pub fn check_is_dark(color: &str) -> bool {
    matches!(color, "#eab308" | "#cbd5e1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbplus_core::ops::sidebar::TagGroupView;

    fn tag(id: i64) -> Tag {
        Tag {
            id,
            name: format!("t{id}"),
            color: "#fff".into(),
            connection_id: Some(1),
            database_name: Some("db".into()),
        }
    }

    fn view() -> SidebarView {
        SidebarView {
            groups: vec![
                TagGroupView {
                    tag: tag(1),
                    tables: vec!["a".into(), "c".into()],
                },
                TagGroupView {
                    tag: tag(2),
                    tables: vec![],
                },
            ],
            untagged: vec!["b".into()],
            databases: vec![],
        }
    }

    #[test]
    fn a_z_list_is_sorted_and_deduplicated() {
        assert_eq!(all_tables(&view()), ["a", "b", "c"]);
        assert_eq!(tag_of(&view(), "c").map(|t| t.id), Some(1));
        assert!(tag_of(&view(), "b").is_none());
    }

    #[test]
    fn moving_between_tags_and_untagged_updates_both_sides_sorted() {
        let mut v = view();
        move_table(&mut v, "c", Some(1), Some(2));
        assert_eq!(v.groups[0].tables, ["a"]);
        assert_eq!(v.groups[1].tables, ["c"]);
        move_table(&mut v, "b", None, Some(2));
        assert!(v.untagged.is_empty());
        assert_eq!(v.groups[1].tables, ["b", "c"]);
        move_table(&mut v, "a", Some(1), None);
        assert_eq!(v.untagged, ["a"]);
        let before = v.groups[1].tables.clone();
        move_table(&mut v, "b", Some(2), Some(2));
        assert_eq!(v.groups[1].tables, before, "same tag is a no-op");
    }

    #[test]
    fn search_is_case_insensitive() {
        let names = vec!["Daily Report".to_string(), "orders".to_string()];
        assert_eq!(filter_names(&names, "REPORT"), [&names[0]]);
        assert_eq!(filter_names(&names, "").len(), 2);
    }

    #[test]
    fn sections_start_with_tables_and_untagged_open() {
        let mut s = Sections::default();
        assert!(s.is_open("az-tables") && s.is_open("tag-untagged") && !s.is_open("az-queries"));
        s.toggle("az-tables");
        s.toggle("az-queries");
        assert!(!s.is_open("az-tables") && s.is_open("az-queries"));
    }

    #[test]
    fn sqlite_scopes_by_file() {
        let mut c = crate::workspace::model::test_connection(Engine::Sqlite, None);
        c.host = "/data/shop.sqlite".into();
        assert_eq!(current_database(&c).as_deref(), Some("/data/shop.sqlite"));
        let mut p = crate::workspace::model::test_connection(Engine::Postgres, None);
        p.database_name = Some("app".into());
        assert_eq!(current_database(&p).as_deref(), Some("app"));
        p.database_name = Some(String::new());
        assert!(current_database(&p).is_none());
    }
}
