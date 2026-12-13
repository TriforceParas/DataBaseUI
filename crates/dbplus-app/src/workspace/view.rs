//! The workspace window: title bar, status and the area the navbar, sidebar, tabs and views
//! fill in the following phase-4 steps.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::session::WorkspaceSession;
use crate::chrome::{title_bar, CloseConfirm, WindowControls};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::r;

pub struct WorkspaceWindow {
    session: Entity<WorkspaceSession>,
    controls: Entity<WindowControls>,
    close_confirm: Entity<CloseConfirm>,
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
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        // Window gone: close its database session and forget it in the registry.
        let handle = window.window_handle();
        cx.on_release(move |this, cx| {
            this.session.update(cx, |s, cx| s.close(cx));
            crate::shell::forget_workspace(handle, cx);
        })
        .detach();
        Self {
            session,
            controls: cx.new(|_| WindowControls::new()),
            close_confirm,
        }
    }

    pub fn session(&self) -> &Entity<WorkspaceSession> {
        &self.session
    }
}

impl Render for WorkspaceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let session = self.session.read(cx);
        let name = session.connection().name.clone();
        let status = if session.is_reconnecting() {
            "Reconnecting…".to_string()
        } else if session.is_loading() {
            format!("Connecting to {name}…")
        } else if let Some(error) = session.error() {
            error.to_string()
        } else {
            session
                .health()
                .map(|h| h.message.clone())
                .unwrap_or_default()
        };
        let controls = self.controls.clone();
        v_flex()
            .size_full()
            .relative()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(title_bar(
                div().text_size(r(14.0)).child(name),
                controls,
                window,
                cx,
            ))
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
