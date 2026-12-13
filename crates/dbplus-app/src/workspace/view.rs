//! The workspace window: title bar, status and the area the navbar, sidebar, tabs and views
//! fill in the following phase-4 steps.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::navbar::{Navbar, NavbarEvent};
use super::session::WorkspaceSession;
use super::sidebar::{Sidebar, SidebarEvent};
use super::table_view::{TableView, TableViewEvent};
use super::tabs::Tabs;
use crate::chrome::CloseConfirm;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::toasts::ToastSpec;
use crate::ui::r;
use dbplus_core::prefs::RememberedTab;

pub struct WorkspaceWindow {
    session: Entity<WorkspaceSession>,
    navbar: Entity<Navbar>,
    sidebar: Entity<Sidebar>,
    close_confirm: Entity<CloseConfirm>,
    tabs: Tabs,
    sidebar_open: bool,
    search: String,
    tabs_scroll: ScrollHandle,
    table_views: std::collections::HashMap<String, Entity<TableView>>,
    /// What was last written to the remembered tabs, so unchanged tabs cost no write.
    remembered: Vec<RememberedTab>,
    /// Saved queries to reopen once the sidebar has loaded them.
    pending_queries: Vec<i64>,
    preferences: Option<Entity<super::preferences::Preferences>>,
}

impl WorkspaceWindow {
    pub fn new(
        session: Entity<WorkspaceSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let close_confirm = cx.new(|cx| CloseConfirm::new(window, cx));
        // The native close button asks first ("Close Window?"); confirming removes the window.
        window.on_window_should_close(cx, |window, cx| {
            crate::chrome::request_close(window, cx);
            false
        });
        let connection = session.read(cx).connection().clone();
        let navbar = cx.new(|cx| Navbar::new(connection, window, cx));
        cx.subscribe_in(&navbar, window, Self::on_navbar).detach();
        let sidebar = cx.new(|cx| Sidebar::new(session.clone(), cx));
        cx.subscribe_in(&sidebar, window, Self::on_sidebar).detach();
        cx.observe(&session, |this, session, cx| {
            let (health, reconnecting) = {
                let s = session.read(cx);
                (s.health().cloned(), s.is_reconnecting())
            };
            this.navbar
                .update(cx, |n, cx| n.set_health(health, reconnecting, cx));
            cx.notify();
        })
        .detach();
        // Window gone: close its database session and forget it in the registry.
        let handle = window.window_handle();
        cx.on_release(move |this, cx| {
            this.session.update(cx, |s, cx| s.close(cx));
            crate::shell::forget_workspace(handle, cx);
        })
        .detach();
        let mut this = Self {
            session,
            navbar,
            sidebar,
            close_confirm,
            tabs: Tabs::default(),
            sidebar_open: true,
            search: String::new(),
            tabs_scroll: ScrollHandle::new(),
            table_views: std::collections::HashMap::new(),
            remembered: Vec::new(),
            pending_queries: Vec::new(),
            preferences: None,
        };
        this.load_saved_connections(window, cx);
        this.restore_tabs(cx);
        this
    }

    /// Reopens the tabs remembered for this connection once, when the welcome screen asked for it
    /// ("Continue"). Saved queries wait until the sidebar has loaded them.
    fn restore_tabs(&mut self, cx: &mut Context<Self>) {
        let id = self.session.read(cx).connection().id;
        let services = cx.global_mut::<crate::services::Services>();
        let restore = services.prefs.take_tab_restore_request(id);
        let remembered = services.prefs.recall_tabs(id);
        if restore {
            services.save_prefs();
        }
        self.remembered = remembered.clone();
        if !restore {
            return;
        }
        let database = self.current_database_name(cx);
        for tab in &remembered {
            match tab {
                RememberedTab::Table {
                    title,
                    database_name,
                } if database_name.as_deref().is_none_or(|d| d == database) => {
                    self.tabs.pin_table(&database, title);
                }
                RememberedTab::SavedQuery { saved_query_id, .. } => {
                    self.pending_queries.push(*saved_query_id);
                }
                _ => {}
            }
        }
        if let Some(first) = self.tabs.all().first().map(|t| t.id.clone()) {
            self.tabs.activate(&first);
        }
        self.sync_current_table(cx);
    }

    fn open_pending_queries(&mut self, cx: &mut Context<Self>) {
        if self.pending_queries.is_empty() {
            return;
        }
        let queries: Vec<_> = self.sidebar.read(cx).queries().to_vec();
        for id in std::mem::take(&mut self.pending_queries) {
            if let Some(q) = queries.iter().find(|q| q.id == id) {
                self.tabs.open_saved_query(q.id, &q.name);
            }
        }
        cx.notify();
    }

    /// Saves the open table and saved-query tabs when they changed.
    fn persist_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.pending_queries.is_empty() {
            return;
        }
        let current = self.current_database_name(cx);
        let tabs: Vec<RememberedTab> = self
            .tabs
            .all()
            .iter()
            .filter_map(|tab| match tab.kind {
                super::tabs::TabKind::Table if !tab.preview => Some(RememberedTab::Table {
                    title: tab.title.clone(),
                    database_name: Some(tab.database.clone().unwrap_or_else(|| current.clone())),
                }),
                super::tabs::TabKind::Query => {
                    tab.saved_query_id
                        .map(|saved_query_id| RememberedTab::SavedQuery {
                            title: tab.title.clone(),
                            saved_query_id,
                        })
                }
                _ => None,
            })
            .collect();
        if tabs == self.remembered {
            return;
        }
        let id = self.session.read(cx).connection().id;
        let services = cx.global_mut::<crate::services::Services>();
        services.prefs.remember_tabs(id, tabs.clone());
        services.save_prefs();
        self.remembered = tabs;
    }

    /// Opens (and pins) a table tab, as a double click in the sidebar does.
    pub fn open_table(&mut self, table: &str, cx: &mut Context<Self>) {
        let database = self.current_database_name(cx);
        self.tabs.pin_table(&database, table);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub fn session(&self) -> &Entity<WorkspaceSession> {
        &self.session
    }

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn sidebar_open(&self) -> bool {
        self.sidebar_open
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    fn load_saved_connections(&self, window: &mut Window, cx: &mut Context<Self>) {
        let task = cx
            .global::<crate::services::Services>()
            .backend
            .call(|s| async move { dbplus_core::ops::connection::list_connections(&s).await });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(list) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.navbar
                        .update(cx, |n, cx| n.set_saved_connections(list, cx))
                });
            }
        })
        .detach();
    }

    pub(super) fn activate_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.activate(id);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(super) fn pin_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.pin(id);
        cx.notify();
    }

    pub(super) fn close_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.close(id);
        self.table_views.remove(id);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(super) fn reorder_tabs(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.tabs.reorder(from, to);
        cx.notify();
    }

    fn current_database_name(&self, cx: &App) -> String {
        super::sidebar::model::current_database(self.session.read(cx).connection())
            .unwrap_or_default()
    }

    fn sync_current_table(&mut self, cx: &mut Context<Self>) {
        let table = self
            .tabs
            .active()
            .filter(|t| t.kind == super::tabs::TabKind::Table)
            .map(|t| t.title.clone());
        self.sidebar
            .update(cx, |s, cx| s.set_current_table(table, cx));
    }

    /// The table view of a tab, created on first use and kept while the tab lives.
    fn ensure_table_view(
        &mut self,
        id: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TableView> {
        if let Some(view) = self.table_views.get(id) {
            return view.clone();
        }
        let session = self.session.clone();
        let table = table.to_string();
        let view = cx.new(|cx| TableView::new(session, table, window, cx));
        cx.subscribe_in(
            &view,
            window,
            |_, _, event: &TableViewEvent, window, cx| match event {
                TableViewEvent::Logged { .. } => {}
                TableViewEvent::InsertRow
                | TableViewEvent::DeleteRows(_)
                | TableViewEvent::OpenFilter => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::info(
                            "Not available yet",
                            "Row editing and filters arrive with the editing workflow.",
                        ),
                    );
                }
                TableViewEvent::Export(..) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::info(
                            "Not available yet",
                            "Export to file arrives with the export feature.",
                        ),
                    );
                }
            },
        )
        .detach();
        self.table_views.insert(id.to_string(), view.clone());
        view
    }

    /// Whether a write may go ahead; otherwise shows the toast explaining why not.
    fn allow_write(
        &self,
        write: super::model::Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let connection = self.session.read(cx).connection().clone();
        match super::model::write_guard(&connection, write) {
            None => true,
            Some((title, message)) => {
                crate::toasts::show(window, cx, ToastSpec::info(title, message));
                false
            }
        }
    }

    fn on_sidebar(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let database = self.current_database_name(cx);
        match event {
            SidebarEvent::TableClick(table) => {
                let (_, dropped) = self.tabs.preview_table(&database, table);
                if let Some(old) = dropped {
                    self.table_views.remove(&old);
                }
            }
            SidebarEvent::TableDoubleClick(table) => {
                self.tabs.pin_table(&database, table);
            }
            SidebarEvent::OpenQuery(query) => {
                self.tabs.open_saved_query(query.id, &query.name);
            }
            SidebarEvent::Refreshed => {
                self.open_pending_queries(cx);
                self.navbar.update(cx, |n, cx| n.set_refreshing(false, cx));
            }
            SidebarEvent::SwitchDatabase(db) => {
                let db = db.clone();
                self.session.update(cx, |s, cx| s.start(Some(db), cx));
            }
            SidebarEvent::EditSchema(_)
            | SidebarEvent::DuplicateTable(_)
            | SidebarEvent::TruncateTable(_)
            | SidebarEvent::DropTable(_)
                if self.allow_write(super::model::Write::Schema, window, cx) =>
            {
                crate::toasts::show(
                    window,
                    cx,
                    ToastSpec::info(
                        "Not available yet",
                        "Schema changes arrive with the schema workflow.",
                    ),
                );
            }
            _ => {}
        }
        self.sync_current_table(cx);
        cx.notify();
    }

    fn on_navbar(
        &mut self,
        _: &Entity<Navbar>,
        event: &NavbarEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NavbarEvent::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                let open = self.sidebar_open;
                self.navbar.update(cx, |n, cx| n.set_sidebar_open(open, cx));
            }
            NavbarEvent::SearchChanged(text) => {
                self.search = text.clone();
                let text = text.clone();
                self.sidebar.update(cx, |s, cx| s.set_search(text, cx));
            }
            NavbarEvent::Refresh => {
                self.navbar.update(cx, |n, cx| n.set_refreshing(true, cx));
                self.sidebar.update(cx, |s, cx| s.refresh(true, cx));
            }
            NavbarEvent::SwitchConnection(connection) => {
                crate::shell::switch_connection(connection.as_ref().clone(), cx);
            }
            NavbarEvent::Preferences => {
                let prefs = cx.new(super::preferences::Preferences::new);
                cx.subscribe(
                    &prefs,
                    |this, _, _: &super::preferences::PreferencesEvent, cx| {
                        this.preferences = None;
                        cx.notify();
                    },
                )
                .detach();
                self.preferences = Some(prefs);
            }
            NavbarEvent::NewQuery => {
                self.tabs.add_query();
            }
            NavbarEvent::NewTable => {
                let database = self.session.read(cx).connection().database_name.clone();
                self.tabs.add_table_creator(database);
            }
            _ => {}
        }
        self.sync_current_table(cx);
        cx.notify();
    }
}

impl Render for WorkspaceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let tag_colors: std::collections::HashMap<String, String> = self
            .sidebar
            .read(cx)
            .data()
            .groups
            .iter()
            .flat_map(|g| {
                g.tables
                    .iter()
                    .map(|table| (table.clone(), g.tag.color.clone()))
            })
            .collect();
        self.persist_tabs(cx);
        let active_tab = self.tabs.active().cloned();
        let table_view = match &active_tab {
            Some(tab) if tab.kind == super::tabs::TabKind::Table => {
                Some(self.ensure_table_view(&tab.id, &tab.title, window, cx))
            }
            _ => None,
        };
        let session = self.session.read(cx);
        let status = if session.is_loading() {
            format!("Connecting to {}…", session.connection().name)
        } else {
            session.error().map(str::to_string).unwrap_or_default()
        };
        let content: AnyElement = if let Some(view) = table_view {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(tab) = &active_tab {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(hsla(t.text_secondary))
                .child(format!("{} — coming in a later step", tab.title))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(r(12.0))
                .text_color(hsla(t.text_muted))
                .child(if status.is_empty() {
                    "No tabs open".to_string()
                } else {
                    status.clone()
                })
                .when(status.is_empty(), |el| {
                    el.child(
                        div()
                            .id("open-new-query")
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .bg(hsla(t.accent_primary))
                            .text_color(gpui_kit::white())
                            .cursor_pointer()
                            .child("Open New Query")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tabs.add_query();
                                cx.notify();
                            })),
                    )
                })
                .into_any_element()
        };
        v_flex()
            .size_full()
            .relative()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(self.navbar.clone())
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar_open, |el| el.child(self.sidebar.clone()))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .bg(hsla(t.bg_primary))
                            .child(super::tab_bar::render(
                                &self.tabs,
                                &self.tabs_scroll,
                                |tab| {
                                    (tab.kind == super::tabs::TabKind::Table)
                                        .then(|| tag_colors.get(&tab.title).cloned())
                                        .flatten()
                                },
                                cx,
                            ))
                            .child(content),
                    ),
            )
            .children(self.preferences.clone())
            .child(self.close_confirm.clone())
    }
}
