//! The workspace window: title bar, status and the area the navbar, sidebar, tabs and views
//! fill in the following phase-4 steps.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::navbar::{Navbar, NavbarEvent};
use super::query::relaxed_dialog::{RelaxedDialog, RelaxedEvent};
use super::query::save_dialog::{SaveDialog, SaveDialogEvent};
use super::query::{QueryView, QueryViewEvent};
use super::session::WorkspaceSession;
use super::sidebar::{Sidebar, SidebarEvent};
use super::table_view::{TableView, TableViewEvent};
use super::tabs::Tabs;
use crate::chrome::CloseConfirm;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::toasts::ToastSpec;
use crate::ui::r;
use dbplus_core::prefs::RememberedTab;

/// Which right-hand panel is drawn on top while one hands over to the other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RightPane {
    Changelog,
    EditPane,
}

/// How long the panel being replaced stays: the new one's slide-in (300 ms) plus a frame.
const PANEL_HANDOVER: std::time::Duration = std::time::Duration::from_millis(320);

pub struct WorkspaceWindow {
    session: Entity<WorkspaceSession>,
    navbar: Entity<Navbar>,
    sidebar: Entity<Sidebar>,
    close_confirm: Entity<CloseConfirm>,
    tabs: Tabs,
    sidebar_open: bool,
    /// The right-hand panel drawn on top while one hands over to the other.
    right_top: RightPane,
    /// Sidebar width and opacity, 0 ↔ 1 over 0.15 s ease-out (`.sidebar` transition).
    sidebar_anim: crate::ui::transition::Transition,
    search: String,
    tabs_scroll: ScrollHandle,
    tab_motion: super::tab_motion::TabMotion,
    table_views: std::collections::HashMap<String, Entity<TableView>>,
    /// What was last written to the remembered tabs, so unchanged tabs cost no write.
    remembered: Vec<RememberedTab>,
    /// Saved queries to reopen once the sidebar has loaded them.
    pending_queries: Vec<i64>,
    preferences: Option<Entity<super::preferences::Preferences>>,
    query_views: std::collections::HashMap<String, Entity<QueryView>>,
    save_dialog: Option<(String, Entity<SaveDialog>)>,
    relaxed_dialog: Option<(String, Entity<RelaxedDialog>)>,
    changelog: Entity<super::changelog::Changelog>,
    edit_pane: Entity<super::edit_pane::EditPane>,
    schema_grids: std::collections::HashMap<String, Entity<super::grid::view::DataGrid>>,
    logs: Option<(String, Entity<super::logs_view::LogsView>)>,
    diagram: Option<(String, Entity<super::schema_diagram::SchemaDiagram>)>,
    creators: std::collections::HashMap<String, Entity<super::table_creator::TableCreator>>,
    manager: Option<Entity<super::database_manager::DatabaseManager>>,
    duplicate_dialog: Option<Entity<super::duplicate_dialog::DuplicateDialog>>,
    filter_modal: Option<(String, Entity<super::filter_modal::FilterModal>)>,
    error_summary: Option<Entity<super::error_summary::ErrorSummary>>,
    /// Id of the running preview/apply, so it can be cancelled.
    change_op: Option<String>,
    /// A confirm run (schema statements, previews, applies) is in progress.
    confirm_running: bool,
    failed: Vec<changelog_flow::Failed>,
}

mod changelog_flow;
mod editing;
mod filtering;
mod table_ops;
pub use table_ops::TableOp;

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
            right_top: RightPane::Changelog,
            sidebar_anim: crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(150),
                crate::ui::easing::ease_out,
                1.0,
            ),
            search: String::new(),
            tabs_scroll: ScrollHandle::new(),
            tab_motion: Default::default(),
            table_views: std::collections::HashMap::new(),
            remembered: Vec::new(),
            pending_queries: Vec::new(),
            preferences: None,
            query_views: std::collections::HashMap::new(),
            save_dialog: None,
            relaxed_dialog: None,
            changelog: changelog_flow::new_changelog(window, cx),
            edit_pane: editing::new_edit_pane(window, cx),
            schema_grids: std::collections::HashMap::new(),
            logs: None,
            diagram: None,
            creators: std::collections::HashMap::new(),
            manager: None,
            duplicate_dialog: None,
            filter_modal: None,
            error_summary: None,
            change_op: None,
            confirm_running: false,
            failed: Vec::new(),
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

    /// The query view of a tab, created on first use. Saved queries start with their stored text.
    fn ensure_query_view(
        &mut self,
        id: &str,
        saved_query_id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<QueryView> {
        if let Some(view) = self.query_views.get(id) {
            return view.clone();
        }
        let text = saved_query_id
            .and_then(|qid| {
                self.sidebar
                    .read(cx)
                    .queries()
                    .iter()
                    .find(|q| q.id == qid)
                    .map(|q| q.query.clone())
            })
            .unwrap_or_default();
        let session = self.session.clone();
        let view = cx.new(|cx| QueryView::new(session, text, saved_query_id, window, cx));
        let tables = super::sidebar::model::all_tables(self.sidebar.read(cx).data());
        view.update(cx, |v, _| v.set_tables(tables));
        let tab_id = id.to_string();
        cx.subscribe_in(
            &view,
            window,
            move |this, view, event: &QueryViewEvent, window, cx| {
                this.on_query_event(&tab_id, view, event, window, cx)
            },
        )
        .detach();
        view.update(cx, |v, cx| v.focus_editor(window, cx));
        self.query_views.insert(id.to_string(), view.clone());
        view
    }

    fn on_query_event(
        &mut self,
        tab_id: &str,
        view: &Entity<QueryView>,
        event: &QueryViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            QueryViewEvent::Logged {
                query,
                ok,
                error,
                rows,
            } => {
                self.record_run(query, *ok, false, error.as_deref(), *rows, cx);
            }
            QueryViewEvent::Save { text } => {
                if text.trim().is_empty() {
                    return;
                }
                match view.read(cx).saved_query_id() {
                    Some(id) => self.update_saved_query(tab_id, id, text.clone(), window, cx),
                    None => {
                        let dialog = cx.new(|cx| SaveDialog::new("", window, cx));
                        let tab = tab_id.to_string();
                        let text = text.clone();
                        cx.subscribe_in(
                            &dialog,
                            window,
                            move |this, _, event: &SaveDialogEvent, window, cx| {
                                this.save_dialog = None;
                                if let SaveDialogEvent::Saved(name) = event {
                                    this.save_new_query(
                                        &tab,
                                        name.clone(),
                                        text.clone(),
                                        window,
                                        cx,
                                    );
                                }
                                cx.notify();
                            },
                        )
                        .detach();
                        self.save_dialog = Some((tab_id.to_string(), dialog));
                    }
                }
            }
            QueryViewEvent::RelaxLimits => {
                let dialog = cx.new(|_| RelaxedDialog::default());
                let tab = tab_id.to_string();
                cx.subscribe_in(
                    &dialog,
                    window,
                    move |this, _, event: &RelaxedEvent, window, cx| {
                        this.relaxed_dialog = None;
                        if let RelaxedEvent::Confirmed = event {
                            if let Some(view) = this.query_views.get(&tab).cloned() {
                                view.update(cx, |v, cx| v.run_relaxed(window, cx));
                            }
                        }
                        cx.notify();
                    },
                )
                .detach();
                self.relaxed_dialog = Some((tab_id.to_string(), dialog));
            }
            QueryViewEvent::ExportSql { text } => {
                if !text.trim().is_empty() {
                    let title = self.tab_title(tab_id, "query");
                    self.export_file(&title, "sql", text.clone(), "Query Saved", window, cx);
                }
            }
            QueryViewEvent::Export(format, indices, set) => {
                let text =
                    super::grid::data_text::generate(*format, &set.columns, &set.rows, indices);
                let title = self.tab_title(tab_id, "export");
                self.export_file(&title, format.extension(), text, "Export Saved", window, cx);
            }
        }
        cx.notify();
    }

    /// Stores a redacted activity event for a run (no SQL, names, values or error text).
    pub(super) fn record_run(
        &self,
        query: &str,
        ok: bool,
        has_table: bool,
        error: Option<&str>,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        let event =
            dbplus_core::ops::logging::event_for_run(query, ok, has_table, error, Some(rows));
        let backend = cx.global::<crate::services::Services>().backend.clone();
        backend.spawn_detached({
            let backend = backend.clone();
            async move {
                let _ = backend
                    .call(move |s| async move {
                        dbplus_core::ops::logging::record_app_event(&s, event).await
                    })
                    .await;
            }
        });
        if let Some((_, logs)) = &self.logs {
            // The new event is stored in the background; reload shortly after.
            let logs = logs.clone();
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                logs.update(cx, |l, cx| l.refresh(cx));
            })
            .detach();
        }
    }

    fn tab_title(&self, tab_id: &str, fallback: &str) -> String {
        self.tabs
            .get(tab_id)
            .map(|t| t.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    }

    /// Writes an export into the default export directory and offers to open its folder.
    fn export_file(
        &mut self,
        title: &str,
        extension: &str,
        content: String,
        success_title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = super::export::file_name(title, chrono::Utc::now(), extension);
        let configured = cx
            .global::<crate::services::Services>()
            .prefs
            .default_export_path
            .clone();
        let write = cx.background_executor().spawn(async move {
            let dir = super::export::export_directory(&configured)?;
            super::export::save(&dir, &name, &content)
        });
        cx.spawn_in(window, async move |_, cx| {
            let result = write.await;
            let _ = cx.update(|window, cx| match result {
                Ok(path) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::new(success_title, "Click to open folder").file(path),
                    );
                }
                Err(error) => {
                    crate::toasts::show(window, cx, ToastSpec::error("Export Failed", error));
                }
            });
        })
        .detach();
    }

    fn save_new_query(
        &mut self,
        tab_id: &str,
        name: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let connection = self.session.read(cx).connection().clone();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let (n, t) = (name.clone(), text);
        let task = backend.call(move |s| async move {
            dbplus_core::ops::saved::save_query(
                &s,
                n,
                t,
                connection.id,
                connection.database_name.clone().filter(|d| !d.is_empty()),
            )
            .await
        });
        let tab = tab_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(id) => {
                    this.tabs.set_saved(&tab, id, &name);
                    if let Some(view) = this.query_views.get(&tab) {
                        view.update(cx, |v, cx| v.set_saved_query_id(Some(id), cx));
                    }
                    this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                    cx.notify();
                }
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not save query", error),
                    );
                }
            });
        })
        .detach();
    }

    fn update_saved_query(
        &mut self,
        tab_id: &str,
        id: i64,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .tabs
            .get(tab_id)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::saved::update_query(&s, id, name, text).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.sidebar.update(cx, |s, cx| s.refresh(true, cx)),
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not update query", error),
                    );
                }
            });
        })
        .detach();
    }

    /// Opens a saved query's tab and runs it straight away (sidebar ▶ / context menu).
    fn run_saved_query(
        &mut self,
        query: &dbplus_core::models::SavedQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, _) = self.tabs.open_saved_query(query.id, &query.name);
        let view = self.ensure_query_view(&id, Some(query.id), window, cx);
        view.update(cx, |v, cx| v.run_all(window, cx));
    }

    fn delete_saved_query(
        &mut self,
        query: dbplus_core::models::SavedQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask = crate::dialogs::confirm(
            window,
            cx,
            crate::dialogs::DialogOptions::new(
                "Delete saved query?",
                format!("\"{}\" will be permanently deleted.", query.name),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<crate::services::Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !ask.await {
                return;
            }
            let id = query.id;
            let result = backend
                .call(move |s| async move { dbplus_core::ops::saved::delete_query(&s, id).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    if let Some(tab) = this
                        .tabs
                        .all()
                        .iter()
                        .find(|t| t.saved_query_id == Some(id))
                        .map(|t| t.id.clone())
                    {
                        this.close_tab(&tab, cx);
                    }
                    this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                }
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not delete query", error),
                    );
                }
            });
        })
        .detach();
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

    /// Shows a table in the preview tab, as a single click in the sidebar does.
    pub fn preview_table(&mut self, table: &str, cx: &mut Context<Self>) {
        let database = self.current_database_name(cx);
        let (_, dropped) = self.tabs.preview_table(&database, table);
        if let Some(old) = dropped {
            self.table_views.remove(&old);
            self.sync_changes(cx);
        }
        self.sync_current_table(cx);
        cx.notify();
    }

    pub fn session(&self) -> &Entity<WorkspaceSession> {
        &self.session
    }

    pub fn navbar(&self) -> &Entity<Navbar> {
        &self.navbar
    }

    pub fn edit_pane(&self) -> &Entity<super::edit_pane::EditPane> {
        &self.edit_pane
    }

    pub fn filter_modal(&self) -> Option<&Entity<super::filter_modal::FilterModal>> {
        self.filter_modal.as_ref().map(|(_, m)| m)
    }

    pub fn sidebar_tables(&self, cx: &App) -> Vec<String> {
        super::sidebar::model::all_tables(self.sidebar.read(cx).data())
    }

    pub fn diagram(&self) -> Option<&Entity<super::schema_diagram::SchemaDiagram>> {
        self.diagram.as_ref().map(|(_, d)| d)
    }

    pub fn schema_grid(&self, tab_id: &str) -> Option<&Entity<super::grid::view::DataGrid>> {
        self.schema_grids.get(tab_id)
    }

    pub fn creator(&self, tab_id: &str) -> Option<&Entity<super::table_creator::TableCreator>> {
        self.creators.get(tab_id)
    }

    pub fn manager(&self) -> Option<&Entity<super::database_manager::DatabaseManager>> {
        self.manager.as_ref()
    }

    pub fn changelog(&self) -> &Entity<super::changelog::Changelog> {
        &self.changelog
    }

    /// "Change Application Errors", while it is shown.
    pub fn error_summary(&self) -> Option<&Entity<super::error_summary::ErrorSummary>> {
        self.error_summary.as_ref()
    }

    pub fn table_view(&self, tab_id: &str) -> Option<&Entity<TableView>> {
        self.table_views.get(tab_id)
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
        self.creators.remove(id);
        self.schema_grids.remove(id);
        if self.logs.as_ref().is_some_and(|(tab, _)| tab == id) {
            self.logs = None;
        }
        if self.diagram.as_ref().is_some_and(|(tab, _)| tab == id) {
            self.diagram = None;
        }
        self.table_views.remove(id);
        self.sync_changes(cx);
        self.query_views.remove(id);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(super) fn drag_tab(&mut self, from: usize, grab: f32, x: f32, cx: &mut Context<Self>) {
        let ids = self.tab_ids();
        let drawn = self.tab_slots();
        self.tab_motion
            .drag_to(&ids, &drawn, from, grab, x, std::time::Instant::now());
        cx.notify();
    }

    /// The drag ended (dropped on the strip or released anywhere: like dnd-kit with its
    /// horizontal-axis modifier, the last slot the tab was over counts).
    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        let ids = self.tab_ids();
        if let Some((from, to)) = self.tab_motion.finish(&ids, std::time::Instant::now()) {
            self.reorder_tabs(from, to, cx);
        }
        cx.notify();
    }

    /// Where the tabs were last drawn and the drag in progress (tests).
    pub fn tab_motion(&self) -> &super::tab_motion::TabMotion {
        &self.tab_motion
    }

    /// Where the tabs are drawn now, in window pixels.
    pub fn tab_slots(&self) -> Vec<super::tab_motion::Slot> {
        super::tab_bar::slots(&self.tabs_scroll, self.tabs.all().len())
    }

    /// Vertical centre of the tab row, in window pixels (tests).
    pub fn tab_row_centre(&self) -> Option<f32> {
        self.tabs_scroll
            .bounds_for_item(0)
            .map(|b| f32::from(b.center().y))
    }

    fn tab_ids(&self) -> Vec<String> {
        self.tabs.all().iter().map(|t| t.id.clone()).collect()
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
        self.sync_edit_pane(cx);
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
        let tab = id.to_string();
        cx.subscribe_in(
            &view,
            window,
            move |this, view, event: &TableViewEvent, window, cx| match event {
                TableViewEvent::Logged {
                    query,
                    ok,
                    error,
                    rows,
                } => {
                    this.record_run(query, *ok, true, error.as_deref(), *rows, cx);
                }
                TableViewEvent::InsertRow => this.on_insert_row(&tab, window, cx),
                TableViewEvent::DeleteRows(rows) => {
                    this.on_delete_rows(&tab, rows.clone(), window, cx)
                }
                TableViewEvent::EditCell { row, column, value } => {
                    this.on_edit_cell(&tab, *row, column.clone(), value.clone(), window, cx)
                }
                TableViewEvent::RestoreRow(row) => view.update(cx, |v, cx| v.restore_row(*row, cx)),
                // Interacting with a preview tab keeps it (React `pinActiveTab`), so a later
                // sidebar click cannot replace it and drop its selection or pending edits.
                TableViewEvent::ChangesChanged => {
                    if !view.read(cx).changes().is_empty() {
                        this.tabs.pin(&tab);
                    }
                    this.sync_changes(cx)
                }
                TableViewEvent::SelectionChanged => {
                    if !view.read(cx).checked_rows(cx).is_empty() {
                        this.tabs.pin(&tab);
                    }
                    this.sync_edit_pane(cx)
                }
                TableViewEvent::OpenFilter => this.open_filter(&tab, window, cx),
                TableViewEvent::ExportReady {
                    extension, text, ..
                } => {
                    let title = view.read(cx).table().to_string();
                    this.export_file(&title, extension, text.clone(), "Export Saved", window, cx);
                }
                TableViewEvent::ExportFailed(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Export Failed", error.clone()),
                    );
                }
            },
        )
        .detach();
        self.table_views.insert(id.to_string(), view.clone());
        self.load_saved_filters(id, cx);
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
                let tables = super::sidebar::model::all_tables(self.sidebar.read(cx).data());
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
                if self.allow_write(super::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.duplicate_table(&table, window, cx);
            }
            SidebarEvent::TruncateTable(table)
                if self.allow_write(super::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.confirm_table_op(&table, false, window, cx);
            }
            SidebarEvent::DropTable(table)
                if self.allow_write(super::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.confirm_table_op(&table, true, window, cx);
            }
            SidebarEvent::EditSchema(table)
                if self.allow_write(super::model::Write::Schema, window, cx) =>
            {
                let table = table.clone();
                self.edit_schema(&table, window, cx);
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
                let prefs = cx.new(super::preferences::Preferences::new);
                cx.subscribe(
                    &prefs,
                    |this, _, _: &super::preferences::PreferencesEvent, cx| {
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
            NavbarEvent::NewTable if self.allow_write(super::model::Write::Schema, window, cx) => {
                self.open_table_creator(cx);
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
        let query_view = match &active_tab {
            Some(tab) if tab.kind == super::tabs::TabKind::Query => {
                Some(self.ensure_query_view(&tab.id, tab.saved_query_id, window, cx))
            }
            _ => None,
        };
        let creator = match &active_tab {
            Some(tab) if tab.kind == super::tabs::TabKind::CreateTable => {
                Some(self.ensure_creator(&tab.id, window, cx))
            }
            _ => None,
        };
        let schema_grid = match &active_tab {
            Some(tab) if tab.kind == super::tabs::TabKind::SchemaInfo => {
                self.schema_grids.get(&tab.id).cloned()
            }
            _ => None,
        };
        let logs_view = match (&active_tab, &self.logs) {
            (Some(tab), Some((id, view)))
                if tab.kind == super::tabs::TabKind::Logs && tab.id == *id =>
            {
                Some(view.clone())
            }
            _ => None,
        };
        let diagram = match (&active_tab, &self.diagram) {
            (Some(tab), Some((id, view)))
                if tab.kind == super::tabs::TabKind::SchemaDiagram && tab.id == *id =>
            {
                Some(view.clone())
            }
            _ => None,
        };
        // A tab drag released off the strip ends without a drop event.
        if self.tab_motion.is_dragging() && !cx.has_active_drag() {
            self.finish_tab_drag(cx);
        }
        let now = std::time::Instant::now();
        let sidebar_level = self.sidebar_anim.level(now);
        if self.sidebar_anim.is_animating(now) {
            window.request_animation_frame();
        }
        let content: AnyElement = if let Some(view) = logs_view {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(view) = diagram {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(view) = schema_grid {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(view) = creator {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(view) = table_view {
            div().flex_1().min_h_0().child(view).into_any_element()
        } else if let Some(view) = query_view {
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
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                // Escape closes the changelog panel, unless something on top is handling it.
                if event.keystroke.key == "escape"
                    && this.changelog.read(cx).is_open()
                    && this.preferences.is_none()
                    && this.error_summary.is_none()
                {
                    this.set_changelog_open(false, cx);
                }
                if event.keystroke.key == "escape"
                    && this.edit_pane.read(cx).is_open()
                    && this.preferences.is_none()
                    && this.error_summary.is_none()
                {
                    this.set_edit_pane_open(false, cx);
                }
            }))
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(self.navbar.clone())
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .when(sidebar_level > 0.0, |el| {
                        el.child(
                            div()
                                .w(r(super::sidebar::WIDTH * sidebar_level))
                                .h_full()
                                .flex_none()
                                .overflow_hidden()
                                .opacity(sidebar_level)
                                .child(
                                    div()
                                        .w(r(super::sidebar::WIDTH))
                                        .h_full()
                                        .child(self.sidebar.clone()),
                                ),
                        )
                    })
                    .child(
                        // `h_flex` centres its children; the column must fill the height instead.
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .bg(hsla(t.bg_primary))
                            .child(super::tab_bar::render(
                                &self.tabs,
                                &self.tab_motion,
                                &self.tabs_scroll,
                                |tab| {
                                    (tab.kind == super::tabs::TabKind::Table)
                                        .then(|| tag_colors.get(&tab.title).cloned())
                                        .flatten()
                                },
                                window,
                                cx,
                            ))
                            .child(content),
                    )
                    .child({
                        // The two panels share one column; the newer one is drawn over the older.
                        let (c, e) = (
                            self.changelog.read(cx).level(now),
                            self.edit_pane.read(cx).level(now),
                        );
                        let slot = |panel: AnyElement| {
                            div().absolute().top_0().bottom_0().right_0().child(panel)
                        };
                        let (changelog, edit) = (
                            slot(self.changelog.clone().into_any_element()),
                            slot(self.edit_pane.clone().into_any_element()),
                        );
                        let ordered = if self.right_top == RightPane::Changelog {
                            [edit, changelog]
                        } else {
                            [changelog, edit]
                        };
                        div()
                            .relative()
                            .h_full()
                            .flex_none()
                            .w(r(super::changelog::WIDTH * c.max(e)))
                            .children(ordered)
                    }),
            )
            .children(self.filter_modal.as_ref().map(|(_, m)| {
                div()
                    .absolute()
                    .top(r(80.0))
                    .right(r(32.0))
                    .child(m.clone())
            }))
            .children(self.preferences.clone())
            .children(
                self.sidebar
                    .read(cx)
                    .tag_dialog()
                    .cloned()
                    .map(modal_backdrop),
            )
            .children(self.duplicate_dialog.clone().map(modal_backdrop))
            .children(self.manager.clone().map(modal_backdrop))
            .children(
                self.error_summary
                    .as_ref()
                    .map(|d| modal_backdrop(d.clone())),
            )
            .children(
                self.save_dialog
                    .as_ref()
                    .map(|(_, d)| modal_backdrop(d.clone())),
            )
            .children(
                self.relaxed_dialog
                    .as_ref()
                    .map(|(_, d)| modal_backdrop(d.clone())),
            )
            .child(self.close_confirm.clone())
    }
}

/// A dimmed full-window layer centring `child` (the saved-query and relaxed-limits modals).
fn modal_backdrop(child: impl IntoElement) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::black().opacity(0.5))
        .occlude()
        .child(child)
}
