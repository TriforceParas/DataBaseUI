//! The workspace window: title bar, status and the area the navbar, sidebar, tabs and views
//! fill in the following phase-4 steps.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::navbar::{Navbar, NavbarEvent};
use super::session::WorkspaceSession;
use super::tabs::Tabs;
use crate::chrome::CloseConfirm;
use crate::theme::gpui_theme::{hsla, AppTheme};

pub struct WorkspaceWindow {
    session: Entity<WorkspaceSession>,
    navbar: Entity<Navbar>,
    close_confirm: Entity<CloseConfirm>,
    tabs: Tabs,
    sidebar_open: bool,
    search: String,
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
        let this = Self {
            session,
            navbar,
            close_confirm,
            tabs: Tabs::default(),
            sidebar_open: true,
            search: String::new(),
        };
        this.load_saved_connections(window, cx);
        this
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
            NavbarEvent::SearchChanged(text) => self.search = text.clone(),
            NavbarEvent::NewQuery => {
                self.tabs.add_query();
            }
            NavbarEvent::NewTable => {
                let database = self.session.read(cx).connection().database_name.clone();
                self.tabs.add_table_creator(database);
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Render for WorkspaceWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let session = self.session.read(cx);
        let status = if session.is_loading() {
            format!("Connecting to {}…", session.connection().name)
        } else {
            session.error().map(str::to_string).unwrap_or_default()
        };
        v_flex()
            .size_full()
            .relative()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(self.navbar.clone())
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(hsla(t.text_secondary))
                    .child(status),
            )
            .child(self.close_confirm.clone())
    }
}
