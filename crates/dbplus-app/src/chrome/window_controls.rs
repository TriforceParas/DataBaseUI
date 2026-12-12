//! Minimize / maximize / close for the custom title bar (port of `WindowControls.tsx` and
//! `WindowControls.module.css`): three 46 px wide buttons filling the bar's height, 80 ms
//! hover fade, the close button turning red.

use std::time::Instant;

use gpui_kit::*;

use super::close_confirm;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::transition::Transition;
use crate::ui::{icon, r};

const CLOSE_RED: Color = Color {
    r: 0xef,
    g: 0x44,
    b: 0x44,
    a: 255,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Minimize,
    Maximize,
    Close,
}

pub struct WindowControls {
    minimize: Transition,
    maximize: Transition,
    close: Transition,
}

impl WindowControls {
    pub fn new() -> Self {
        Self {
            minimize: Transition::quick(0.0),
            maximize: Transition::quick(0.0),
            close: Transition::quick(0.0),
        }
    }

    fn transition(&mut self, control: Control) -> &mut Transition {
        match control {
            Control::Minimize => &mut self.minimize,
            Control::Maximize => &mut self.maximize,
            Control::Close => &mut self.close,
        }
    }

    fn button(&self, control: Control, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let level = match control {
            Control::Minimize => self.minimize.level(now),
            Control::Maximize => self.maximize.level(now),
            Control::Close => self.close.level(now),
        };
        let (glyph, size, title, area) = match control {
            Control::Minimize => (
                AppIcon::VscChromeMinimize,
                16.0,
                "Minimize",
                WindowControlArea::Min,
            ),
            Control::Maximize => (
                AppIcon::VscChromeMaximize,
                14.0,
                "Maximize",
                WindowControlArea::Max,
            ),
            Control::Close => (
                AppIcon::VscChromeClose,
                18.0,
                "Close",
                WindowControlArea::Close,
            ),
        };
        // Fading from transparent leaves the colour unchanged and only raises the alpha.
        let hover_bg = if control == Control::Close {
            CLOSE_RED
        } else {
            t.bg_tertiary
        };
        let fg = if control == Control::Close {
            t.text_primary.mix(
                100.0 * (1.0 - level),
                Color {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            )
        } else {
            t.text_primary
        };
        div()
            .id(SharedString::from(format!("window-control-{title}")))
            .w(r(46.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(
                hover_bg.with_alpha(level * f32::from(hover_bg.a) / 255.0),
            ))
            .window_control_area(area)
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.transition(control).set_target(
                    if *hovered { 1.0 } else { 0.0 },
                    cx.background_executor().now(),
                );
                window.refresh();
            }))
            .on_click(cx.listener(move |_, _, window, cx| {
                cx.stop_propagation();
                match control {
                    Control::Minimize => window.minimize_window(),
                    Control::Maximize => window.zoom_window(),
                    Control::Close => close_confirm::request(window, cx),
                }
            }))
            .child(icon(glyph, size, hsla(fg)))
    }
}

impl Default for WindowControls {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for WindowControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if [self.minimize, self.maximize, self.close]
            .iter()
            .any(|t| t.is_animating(now))
        {
            window.request_animation_frame();
        }
        div()
            .flex()
            .items_center()
            .h_full()
            // Pressing a control must not start dragging the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.button(Control::Minimize, now, cx))
            .child(self.button(Control::Maximize, now, cx))
            .child(self.button(Control::Close, now, cx))
    }
}
