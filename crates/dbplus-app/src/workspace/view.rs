//! The workspace window: title bar, status and the area the navbar, sidebar, tabs and views
//! fill in the following phase-4 steps.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::modal_layer::animated_backdrop;
use super::navbar::{Navbar, NavbarEvent};
use super::query::relaxed_dialog::{RelaxedDialog, RelaxedEvent};
use super::query::save_dialog::{SaveDialog, SaveDialogEvent};
use super::query::{QueryView, QueryViewEvent};
use super::session::WorkspaceSession;
use super::sidebar::{Sidebar, SidebarEvent};
use super::table_view::{TableView, TableViewEvent};
use super::tabs::Tabs;
use crate::chrome::CloseConfirm;
use crate::settings::{update_settings, Settings};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::toasts::ToastSpec;
use crate::ui::presence::{self, Lingering};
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
    /// Open/close animations of the modals and the filter builder held as `Option`s.
    preferences_shown: Lingering<Entity<super::preferences::Preferences>>,
    tag_dialog_shown: Lingering<Entity<super::sidebar::tag_dialog::TagDialog>>,
    filter_shown: Lingering<(String, Entity<super::filter_modal::FilterModal>)>,
    query_views: std::collections::HashMap<String, Entity<QueryView>>,
    /// Centred modals: save query, relaxed limits, duplicate table, database manager, errors.
    modals: super::modal_layer::ModalLayer,
    changelog: Entity<super::changelog::Changelog>,
    edit_pane: Entity<super::edit_pane::EditPane>,
    schema_grids: std::collections::HashMap<String, Entity<super::grid::view::DataGrid>>,
    logs: Option<(String, Entity<super::logs_view::LogsView>)>,
    diagram: Option<(String, Entity<super::schema_diagram::SchemaDiagram>)>,
    creators: std::collections::HashMap<String, Entity<super::table_creator::TableCreator>>,
    filter_modal: Option<(String, Entity<super::filter_modal::FilterModal>)>,
    /// Id of the running preview/apply, so it can be cancelled.
    change_op: Option<String>,
    /// A confirm run (schema statements, previews, applies) is in progress.
    confirm_running: bool,
    failed: Vec<changelog_flow::Failed>,
}

mod changelog_flow;
mod editing;
mod events;
mod filtering;
mod queries;
mod table_ops;
mod tabs;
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
            preferences_shown: Lingering::new(presence::MODAL),
            tag_dialog_shown: Lingering::new(presence::MODAL),
            filter_shown: Lingering::new(presence::DROPDOWN),
            query_views: std::collections::HashMap::new(),
            modals: Default::default(),
            changelog: changelog_flow::new_changelog(window, cx),
            edit_pane: editing::new_edit_pane(window, cx),
            schema_grids: std::collections::HashMap::new(),
            logs: None,
            diagram: None,
            creators: std::collections::HashMap::new(),
            filter_modal: None,
            change_op: None,
            confirm_running: false,
            failed: Vec::new(),
        };
        this.follow_saved_connections(cx);
        this.restore_tabs(cx);
        this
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
        self.modals.get()
    }

    pub fn changelog(&self) -> &Entity<super::changelog::Changelog> {
        &self.changelog
    }

    /// "Change Application Errors", while it is shown.
    pub fn error_summary(&self) -> Option<&Entity<super::error_summary::ErrorSummary>> {
        self.modals.get()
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

    /// The navbar's connection switcher follows the shared [`ConnectionStore`].
    fn follow_saved_connections(&mut self, cx: &mut Context<Self>) {
        let store = crate::stores::ConnectionStore::global(cx);
        let list = store.read(cx).connections().to_vec();
        self.navbar
            .update(cx, |n, cx| n.set_saved_connections(list, cx));
        cx.observe(&store, |this: &mut Self, store, cx| {
            let list = store.read(cx).connections().to_vec();
            this.navbar
                .update(cx, |n, cx| n.set_saved_connections(list, cx));
        })
        .detach();
        crate::stores::ConnectionStore::refresh(cx);
    }
}

impl Render for WorkspaceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        // Modals and the filter builder: what to draw, at which animation level.
        let preferences = self
            .preferences_shown
            .sync(self.preferences.as_ref(), window, cx);
        if let Some((view, level)) = &preferences {
            view.update(cx, |p, cx| p.set_presence(*level, cx));
        }
        let tag_dialog = {
            let current = self.sidebar.read(cx).tag_dialog().cloned();
            self.tag_dialog_shown.sync(current.as_ref(), window, cx)
        };
        let filter = self
            .filter_shown
            .sync(self.filter_modal.as_ref(), window, cx);
        let modals = self.modals.render(window, cx);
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
            .key_context(crate::keymap::context::WORKSPACE)
            .on_action(
                cx.listener(|this, _: &crate::actions::popup::Cancel, _, cx| {
                    // Escape closes the side panels, unless something on top is handling it.
                    cx.propagate();
                    if this.preferences.is_some()
                        || this.modals.is_open::<super::error_summary::ErrorSummary>()
                    {
                        return;
                    }
                    if this.changelog.read(cx).is_open() {
                        this.set_changelog_open(false, cx);
                    }
                    if this.edit_pane.read(cx).is_open() {
                        this.set_edit_pane_open(false, cx);
                    }
                }),
            )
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
            .children(filter.map(|((tab, m), level)| {
                let m = presence::drop_style(div(), level, false).child(m);
                // Below its table's Filter button, moved in as needed to stay in the window.
                let button = self
                    .table_views
                    .get(&tab)
                    .map(|v| v.read(cx).filter_button_bounds())
                    .filter(|b| b.size.width > px(0.0));
                match button {
                    Some(b) => deferred(
                        anchored()
                            .position(point(b.left(), b.bottom() + px(6.0)))
                            .snap_to_window_with_margin(px(8.0))
                            .child(m),
                    )
                    .with_priority(1)
                    .into_any_element(),
                    None => div()
                        .absolute()
                        .top(r(80.0))
                        .left(r(32.0))
                        .child(m)
                        .into_any_element(),
                }
            }))
            .children(preferences.map(|(view, _)| view))
            .children(tag_dialog.map(|(dialog, level)| animated_backdrop(dialog, level)))
            .children(modals)
            .child(self.close_confirm.clone())
    }
}
