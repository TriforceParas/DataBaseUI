//! Tab state (port of `useTabs.ts` and the tab handlers of `MainInterface.tsx`): preview versus
//! pinned tabs, reuse of already-open tables, reordering and close-neighbour selection. No UI.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabKind {
    Table,
    Query,
    /// Also used for editing an existing table's schema.
    CreateTable,
    SchemaInfo,
    SchemaDiagram,
    Logs,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tab {
    pub id: String,
    pub kind: TabKind,
    pub title: String,
    /// Preview tabs are shown in italics and replaced by the next preview.
    pub preview: bool,
    pub saved_query_id: Option<i64>,
    pub database: Option<String>,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

#[derive(Default, Debug)]
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<String>,
}

impl Tabs {
    pub fn all(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn active(&self) -> Option<&Tab> {
        let id = self.active.as_deref()?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn get(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn activate(&mut self, id: &str) {
        if self.get(id).is_some() {
            self.active = Some(id.to_string());
        }
    }

    /// "SQL": a new empty query tab.
    pub fn add_query(&mut self) -> String {
        let id = unique("query");
        self.push(Tab {
            id: id.clone(),
            kind: TabKind::Query,
            title: "New Query".into(),
            preview: false,
            saved_query_id: None,
            database: None,
        });
        id
    }

    /// "+": a new table creator tab.
    pub fn add_table_creator(&mut self, database: Option<String>) -> String {
        let id = unique("create-table");
        self.push(Tab {
            id: id.clone(),
            kind: TabKind::CreateTable,
            title: "New Table".into(),
            preview: false,
            saved_query_id: None,
            database,
        });
        id
    }

    /// "Edit schema": a designer tab for an existing table.
    pub fn add_table_editor(&mut self, table: &str, database: Option<String>) -> String {
        let id = unique("edit-table");
        self.push(Tab {
            id: id.clone(),
            kind: TabKind::CreateTable,
            title: format!("Edit: {table}"),
            preview: false,
            saved_query_id: None,
            database,
        });
        id
    }

    /// Opens a saved query, reusing its tab when already open.
    pub fn open_saved_query(&mut self, query_id: i64, name: &str) -> (String, bool) {
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| t.saved_query_id == Some(query_id))
        {
            let id = existing.id.clone();
            self.active = Some(id.clone());
            return (id, false);
        }
        let id = unique(&format!("query-{query_id}"));
        self.push(Tab {
            id: id.clone(),
            kind: TabKind::Query,
            title: name.to_string(),
            preview: false,
            saved_query_id: Some(query_id),
            database: None,
        });
        (id, true)
    }

    /// A tab of a fixed kind and title that only exists once per database (schema info, logs…).
    pub fn open_singleton(&mut self, kind: TabKind, title: &str, database: Option<&str>) -> String {
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| t.kind == kind && t.title == title && t.database.as_deref() == database)
        {
            let id = existing.id.clone();
            self.active = Some(id.clone());
            return id;
        }
        let id = unique("tab");
        self.push(Tab {
            id: id.clone(),
            kind,
            title: title.to_string(),
            preview: false,
            saved_query_id: None,
            database: database.map(str::to_string),
        });
        id
    }

    pub fn table_tab_id(database: &str, table: &str) -> String {
        format!("table-{database}-{table}")
    }

    /// Single click in the sidebar: shows the table in a replaceable preview tab.
    /// Returns the id of the tab now showing the table and the id of a preview tab it replaced
    /// (its per-tab state should be dropped).
    pub fn preview_table(&mut self, database: &str, table: &str) -> (String, Option<String>) {
        let same = |t: &Tab| {
            t.kind == TabKind::Table && t.title == table && t.database.as_deref() == Some(database)
        };
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| same(t) && !t.preview)
            .or_else(|| self.tabs.iter().find(|t| same(t) && t.preview))
        {
            let id = existing.id.clone();
            self.active = Some(id.clone());
            return (id, None);
        }
        let new_id = Self::table_tab_id(database, table);
        if let Some(preview) = self.tabs.iter_mut().find(|t| t.preview) {
            let old = std::mem::replace(&mut preview.id, new_id.clone());
            preview.kind = TabKind::Table;
            preview.title = table.to_string();
            preview.database = Some(database.to_string());
            preview.saved_query_id = None;
            self.active = Some(new_id.clone());
            let dropped = (old != new_id).then_some(old);
            return (new_id, dropped);
        }
        self.push(Tab {
            id: new_id.clone(),
            kind: TabKind::Table,
            title: table.to_string(),
            preview: true,
            saved_query_id: None,
            database: Some(database.to_string()),
        });
        (new_id, None)
    }

    /// Double click on the sidebar item: opens (or pins) the table's tab.
    pub fn pin_table(&mut self, database: &str, table: &str) -> String {
        if let Some(existing) = self.tabs.iter_mut().find(|t| {
            t.kind == TabKind::Table && t.title == table && t.database.as_deref() == Some(database)
        }) {
            existing.preview = false;
            let id = existing.id.clone();
            self.active = Some(id.clone());
            return id;
        }
        let id = Self::table_tab_id(database, table);
        self.push(Tab {
            id: id.clone(),
            kind: TabKind::Table,
            title: table.to_string(),
            preview: false,
            saved_query_id: None,
            database: Some(database.to_string()),
        });
        id
    }

    /// Double click on the tab itself, or an edit made in it.
    pub fn pin(&mut self, id: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.preview = false;
        }
    }

    /// Marks a query tab as the saved query `query_id` (after Save) and names it.
    pub fn set_saved(&mut self, id: &str, query_id: i64, name: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.saved_query_id = Some(query_id);
            tab.title = name.to_string();
        }
    }

    pub fn rename(&mut self, id: &str, title: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.title = title.to_string();
        }
    }

    /// Closes a tab. When it was active, the neighbour to its left (or the first) takes over.
    pub fn close(&mut self, id: &str) -> bool {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        self.tabs.remove(index);
        if self.active.as_deref() == Some(id) {
            self.active = (!self.tabs.is_empty()).then(|| {
                self.tabs[index.saturating_sub(1).min(self.tabs.len() - 1)]
                    .id
                    .clone()
            });
        }
        true
    }

    /// Drag and drop: moves the tab at `from` to position `to` (dnd-kit's `arrayMove`).
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from < self.tabs.len() && to < self.tabs.len() && from != to {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
        }
    }

    fn push(&mut self, tab: Tab) {
        self.active = Some(tab.id.clone());
        self.tabs.push(tab);
    }

    /// Tabs belonging to `database` (tabs without one, such as queries, show everywhere).
    pub fn visible<'a>(&'a self, database: Option<&'a str>) -> impl Iterator<Item = &'a Tab> {
        self.tabs
            .iter()
            .filter(move |t| t.database.is_none() || t.database.as_deref() == database)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_click_replaces_the_preview_tab_and_keeps_pinned_ones() {
        let mut t = Tabs::default();
        let (a, dropped) = t.preview_table("db", "users");
        assert!(dropped.is_none() && t.get(&a).unwrap().preview);
        let (b, dropped) = t.preview_table("db", "orders");
        assert_eq!(dropped.as_deref(), Some(a.as_str()));
        assert_eq!(t.all().len(), 1);
        assert_eq!(t.active_id(), Some(b.as_str()));
        t.pin(&b);
        let (c, dropped) = t.preview_table("db", "items");
        assert!(dropped.is_none());
        assert_eq!(t.all().len(), 2, "the pinned tab stays");
        assert!(t.get(&c).unwrap().preview);
    }

    #[test]
    fn clicking_an_open_table_activates_it_instead_of_opening_another() {
        let mut t = Tabs::default();
        let id = t.pin_table("db", "users");
        t.add_query();
        let (again, _) = t.preview_table("db", "users");
        assert_eq!(again, id);
        assert_eq!(t.active_id(), Some(id.as_str()));
        assert_eq!(t.all().len(), 2);
        assert!(!t.get(&id).unwrap().preview);
    }

    #[test]
    fn double_click_pins_a_preview() {
        let mut t = Tabs::default();
        let (id, _) = t.preview_table("db", "users");
        let pinned = t.pin_table("db", "users");
        assert_eq!(id, pinned);
        assert!(!t.get(&id).unwrap().preview);
        assert_eq!(t.all().len(), 1);
    }

    #[test]
    fn the_same_table_in_another_database_is_a_different_tab() {
        let mut t = Tabs::default();
        let a = t.pin_table("one", "users");
        let b = t.pin_table("two", "users");
        assert_ne!(a, b);
        assert_eq!(t.visible(Some("one")).count(), 1);
    }

    #[test]
    fn closing_the_active_tab_selects_its_left_neighbour_or_the_first() {
        let mut t = Tabs::default();
        let a = t.pin_table("db", "a");
        let b = t.pin_table("db", "b");
        let c = t.pin_table("db", "c");
        assert!(t.close(&c));
        assert_eq!(t.active_id(), Some(b.as_str()));
        t.activate(&a);
        t.close(&a);
        assert_eq!(t.active_id(), Some(b.as_str()));
        t.close(&b);
        assert!(t.is_empty() && t.active_id().is_none());
        assert!(!t.close("missing"));
    }

    #[test]
    fn closing_an_inactive_tab_keeps_the_active_one() {
        let mut t = Tabs::default();
        let a = t.pin_table("db", "a");
        let b = t.pin_table("db", "b");
        t.close(&a);
        assert_eq!(t.active_id(), Some(b.as_str()));
    }

    #[test]
    fn saved_queries_reuse_their_tab_and_singletons_open_once() {
        let mut t = Tabs::default();
        let (a, fresh) = t.open_saved_query(7, "Report");
        assert!(fresh);
        t.add_query();
        let (b, fresh) = t.open_saved_query(7, "Report");
        assert_eq!(a, b);
        assert!(!fresh);
        assert_eq!(t.active_id(), Some(a.as_str()));
        let l1 = t.open_singleton(TabKind::Logs, "Logs", None);
        let l2 = t.open_singleton(TabKind::Logs, "Logs", None);
        assert_eq!(l1, l2);
    }

    #[test]
    fn reorder_moves_like_array_move() {
        let mut t = Tabs::default();
        let ids: Vec<_> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| t.pin_table("db", n))
            .collect();
        t.reorder(0, 2);
        let order: Vec<_> = t.all().iter().map(|x| x.title.as_str()).collect();
        assert_eq!(order, ["b", "c", "a", "d"]);
        t.reorder(3, 0);
        assert_eq!(t.all()[0].id, ids[3]);
        t.reorder(9, 0);
        assert_eq!(t.all().len(), 4);
    }
}
