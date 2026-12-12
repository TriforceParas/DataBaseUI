//! The "Close Window?" modal of the workspace window (port of the modal in `WindowControls.tsx`).
//!
//! It is its own component with its own look, not the shared dialog service: a 300 px minimum
//! card, red confirm button, click on the backdrop cancels.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::r;

const RED: Color = Color {
    r: 0xef,
    g: 0x44,
    b: 0x44,
    a: 255,
};
const RED_HOVER: Color = Color {
    r: 0xdc,
    g: 0x26,
    b: 0x26,
    a: 255,
};

pub struct CloseConfirm {
    open: bool,
}

impl CloseConfirm {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ui::per_window::register::<Self>(window, cx);
        // Alt+F4, the OS close button and the Windows caption close all ask first.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            // `true` lets the window close, which only happens if this modal no longer exists.
            this.update(cx, |this, cx| {
                this.open = true;
                cx.notify();
            })
            .is_err()
        });
        Self { open: false }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }
}

/// Opens the modal in `window`.
pub fn request(window: &Window, cx: &mut App) {
    if let Some(modal) = crate::ui::per_window::lookup::<CloseConfirm>(window, cx) {
        modal.update(cx, |modal, cx| {
            modal.open = true;
            cx.notify();
        });
    } else {
        log::error!("A close confirmation was requested in a window without a CloseConfirm");
    }
}

impl Render for CloseConfirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let t = *cx.global::<AppTheme>().tokens();
        div()
            .id("close-confirm-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.5))
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
            .child(
                v_flex()
                    .id("close-confirm-card")
                    .min_w(r(300.0))
                    .p(r(24.0))
                    .rounded(r(8.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.bg_secondary))
                    .shadow(vec![
                        BoxShadow {
                            color: gpui_kit::black().opacity(0.1),
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(6.),
                            spread_radius: px(-1.),
                            inset: false,
                        },
                        BoxShadow {
                            color: gpui_kit::black().opacity(0.06),
                            offset: point(px(0.), px(2.)),
                            blur_radius: px(4.),
                            spread_radius: px(-1.),
                            inset: false,
                        },
                    ])
                    // Clicks inside the card must not reach the backdrop.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .mb(r(8.0))
                            .text_size(r(17.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hsla(t.text_primary))
                            .child("Close Window?"),
                    )
                    .child(
                        div()
                            .mb(r(24.0))
                            .text_size(r(14.4))
                            .text_color(hsla(t.text_secondary))
                            .child("Are you sure you want to close this connection?"),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(r(12.0))
                            .child(
                                div()
                                    .id("close-confirm-cancel")
                                    .px(r(16.0))
                                    .py(r(8.0))
                                    .rounded(r(4.0))
                                    .border_1()
                                    .border_color(hsla(t.border_color))
                                    .text_size(r(14.4))
                                    .text_color(hsla(t.text_primary))
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(hsla(t.bg_tertiary)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.cancel(cx);
                                    }))
                                    .child("Cancel"),
                            )
                            .child(
                                div()
                                    .id("close-confirm-yes")
                                    .px(r(16.0))
                                    .py(r(8.0))
                                    .rounded(r(4.0))
                                    .bg(hsla(RED))
                                    .text_size(r(14.4))
                                    .text_color(gpui_kit::white())
                                    .cursor_pointer()
                                    .hover(|style| style.bg(hsla(RED_HOVER)))
                                    .on_click(|_, window, cx| {
                                        cx.stop_propagation();
                                        window.remove_window();
                                    })
                                    .child("Yes, Close"),
                            ),
                    ),
            )
            .into_any_element()
    }
}
