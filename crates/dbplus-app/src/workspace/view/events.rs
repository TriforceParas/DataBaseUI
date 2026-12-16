//! Events from the sidebar and the navbar, and the read-only / production write guard.

use super::*;

impl WorkspaceWindow {
    /// Whether a write may go ahead; otherwise shows the toast explaining why not.
    pub(super) fn allow_write(
        &self,
        write: crate::workspace::model::Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let connection = self.session.read(cx).connection().clone();
        match crate::workspace::model::write_guard(&connection, write) {
            None => true,
            Some((title, message)) => {
                crate::toasts::show(window, cx, ToastSpec::info(title, message));
                false
            }
        }
    }

    pub(super) fn on_sidebar(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let database = self.current_database_name(cx);
        match event {
            SidebarEvent::TableClick(table) => self.preview_table(table, cx),
            SidebarEvent::TableDoubleClick(table) => {
                self.tabs.pin_table(&database, table);
            }
            SidebarEvent::OpenQuery(query) => {
                self.tabs.open_saved_query(query.id, &query.name);
            }
            SidebarEvent::RunQuery(query) => {
                let query = query.clone();
                self.run_saved_query(&query, window, cx);
            }
            SidebarEvent::DeleteQuery(id) => {
                let query = self
                    .sidebar
                    .read(cx)
                    .queries()
                    .iter()
                    .find(|q| q.id == *id)
                    .cloned();
                if let Some(query) = query {
                    self.delete_saved_query(query, window, cx);
                }
            }
            SidebarEvent::Refreshed => {
                let tables =
                    crate::workspace::sidebar::model::all_tables(self.sidebar.read(cx).data());
                for view in self.query_views.values() {
                    let tables = tables.clone();
                    view.update(cx, |v, _| v.set_tables(tables));
                }
                self.open_pending_queries(cx);
                self.navbar.update(cx, |n, cx| n.set_refreshing(false, cx));
            }
            SidebarEvent::ManageDatabases => self.open_manager(window, cx),
            SidebarEvent::GetSchema(table) => {
                let table = table.clone();
                self.view_schema(&table, cx);
            }
            SidebarEvent::SwitchDatabase(db) => {
                let db = db.clone();
                self.session.update(cx, |s, cx| s.start(Some(db), cx));
            }
            SidebarEvent::DuplicateTable(table)
                if self.allow_write(crate::workspace::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.duplicate_table(&table, window, cx);
            }
            SidebarEvent::TruncateTable(table)
                if self.allow_write(crate::workspace::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.confirm_table_op(&table, false, window, cx);
            }
            SidebarEvent::DropTable(table)
                if self.allow_write(crate::workspace::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.confirm_table_op(&table, true, window, cx);
            }
            SidebarEvent::EditSchema(table)
                if self.allow_write(crate::workspace::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.edit_schema(&table, window, cx);
            }
            _ => {}
        }
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(super) fn on_navbar(
        &mut self,
        _: &Entity<Navbar>,
        event: &NavbarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NavbarEvent::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                let open = self.sidebar_open;
                self.sidebar_anim
                    .set_target(if open { 1.0 } else { 0.0 }, std::time::Instant::now());
                self.navbar.update(cx, |n, cx| n.set_sidebar_open(open, cx));
            }
            NavbarEvent::SearchChanged(text) => {
                self.search = text.clone();
                let text = text.clone();
                self.sidebar.update(cx, |s, cx| s.set_search(text, cx));
            }
            NavbarEvent::Refresh => {
                // Without a session the sidebar has nothing to fetch and never reports back, so
                // the icon would spin forever.
                if self.session.read(cx).session_id().is_some() {
                    self.navbar.update(cx, |n, cx| n.set_refreshing(true, cx));
                }
                self.sidebar.update(cx, |s, cx| s.refresh(true, cx));
            }
            NavbarEvent::SwitchConnection(connection) => {
                crate::shell::switch_connection(connection.as_ref().clone(), cx);
            }
            NavbarEvent::Preferences => {
                let prefs = cx.new(crate::workspace::preferences::Preferences::new);
                cx.subscribe(
                    &prefs,
                    |this, _, _: &crate::workspace::preferences::PreferencesEvent, cx| {
                        this.preferences = None;
                        this.sync_changes(cx);
                        cx.notify();
                    },
                )
                .detach();
                self.preferences = Some(prefs);
            }
            NavbarEvent::ToggleChangelog => self.toggle_changelog(cx),
            NavbarEvent::ToggleEditPane => self.toggle_edit_pane(cx),
            NavbarEvent::NewQuery => {
                self.tabs.add_query();
            }
            NavbarEvent::OpenSchema => self.open_diagram(window, cx),
            NavbarEvent::OpenLogs => self.open_logs(window, cx),
            NavbarEvent::NewTable
                if self.allow_write(crate::workspace::model::Write::Schema, window, cx) =>
            {
                self.open_table_creator(cx);
            }
            _ => {}
        }
        self.sync_current_table(cx);
        cx.notify();
    }
}
