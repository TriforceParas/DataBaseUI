//! The on-screen part of the toasts (port of `Toast.tsx`): a column of cards centred at the top
//! of the window, 16 px down, below dialogs.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{ToastKind, ToastQueue, ToastSpec, SHOW_FOR, TRANSITION};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

/// Rough height of a one-line toast, used for the slide-in offset (CSS slides by its own height).
const SLIDE_DISTANCE: f32 = 70.0;

#[derive(Default)]
struct Hosts(HashMap<WindowId, WeakEntity<ToastHost>>);

impl Global for Hosts {}

fn accent(kind: ToastKind) -> Color {
    match kind {
        ToastKind::Success => Color {
            r: 0x22,
            g: 0xc5,
            b: 0x5e,
            a: 255,
        },
        ToastKind::Error => Color {
            r: 0xef,
            g: 0x44,
            b: 0x44,
            a: 255,
        },
        ToastKind::Info => Color {
            r: 0x3b,
            g: 0x82,
            b: 0xf6,
            a: 255,
        },
    }
}

fn glyph(kind: ToastKind) -> AppIcon {
    match kind {
        ToastKind::Success => AppIcon::RiCheckboxCircleLine,
        ToastKind::Error => AppIcon::RiErrorWarningLine,
        ToastKind::Info => AppIcon::RiInformationLine,
    }
}

pub struct ToastHost {
    queue: ToastQueue,
}

impl ToastHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let window_id = window.window_handle().window_id();
        let weak = cx.entity().downgrade();
        if !cx.has_global::<Hosts>() {
            cx.set_global(Hosts::default());
        }
        cx.global_mut::<Hosts>().0.insert(window_id, weak);
        cx.on_release(move |_, cx| {
            if cx.has_global::<Hosts>() {
                cx.global_mut::<Hosts>().0.remove(&window_id);
            }
        })
        .detach();
        Self {
            queue: ToastQueue::default(),
        }
    }

    /// Toasts currently on screen (including ones sliding out).
    pub fn len(&self) -> usize {
        self.queue.toasts().len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    fn show(&mut self, spec: ToastSpec, cx: &mut Context<Self>) -> u64 {
        let id = self.queue.push(spec, cx.background_executor().now());
        cx.notify();
        // Auto-dismiss 3 s after it appeared, then remove once it has slid out.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_FOR).await;
            let _ = this.update(cx, |this, cx| this.dismiss(id, cx));
        })
        .detach();
        id
    }

    fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.queue.dismiss(id, cx.background_executor().now());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(TRANSITION + Duration::from_millis(20))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.queue.prune(cx.background_executor().now()) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn activate(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(path) = self
            .queue
            .get(id)
            .and_then(|toast| toast.spec.file_path.clone())
        {
            cx.reveal_path(&path);
        }
        self.dismiss(id, cx);
    }
}

impl Render for ToastHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if self
            .queue
            .toasts()
            .iter()
            .any(|toast| toast.is_animating(now))
            && !cx.reduce_motion()
        {
            window.request_animation_frame();
        }
        let tokens = *cx.global::<AppTheme>().tokens();
        let cards = self.queue.toasts().iter().map(|toast| {
            let id = toast.id;
            let level = if cx.reduce_motion() {
                if toast.is_exiting() {
                    0.0
                } else {
                    1.0
                }
            } else {
                toast.presentation(now).level
            };
            let color = accent(toast.spec.kind);
            let clickable = toast.spec.file_path.is_some();
            // CSS paints a 4 px accent left border and a 1 px neutral border elsewhere; GPUI has one
            // border colour per element, so: accent card > neutral layer (inset 4 px) > content.
            h_flex()
                .id(("toast", id))
                .relative()
                .top(px(-SLIDE_DISTANCE * (1.0 - level)))
                .opacity(level)
                .min_w(r(280.0))
                .max_w(r(400.0))
                .pl(r(4.0))
                .bg(hsla(color))
                .rounded(r(8.0))
                .shadow(vec![BoxShadow {
                    color: gpui_kit::black().opacity(0.3),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .when(clickable, |el| el.cursor_pointer())
                .on_click(cx.listener(move |this, _, _, cx| this.activate(id, cx)))
                .child(
                    h_flex()
                        .flex_1()
                        .py(r(1.0))
                        .pr(r(1.0))
                        .bg(hsla(tokens.border_color))
                        .rounded_r(r(8.0))
                        .child(
                            h_flex()
                                .flex_1()
                                .px(r(16.0))
                                .py(r(12.0))
                                .gap(r(12.0))
                                .items_center()
                                .bg(hsla(tokens.bg_secondary))
                                .rounded_r(r(7.0))
                                .child(icon(glyph(toast.spec.kind), 20.0, hsla(color)))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .child(
                                            div()
                                                .text_size(r(14.4))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(hsla(tokens.text_primary))
                                                .child(toast.spec.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .mt(r(2.0))
                                                .text_size(r(12.8))
                                                .text_color(hsla(tokens.text_secondary))
                                                .child(toast.spec.message.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("toast-close", id))
                                        .p(r(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(r(4.0))
                                        .cursor_pointer()
                                        .hover(move |style| style.bg(hsla(tokens.bg_tertiary)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.dismiss(id, cx);
                                        }))
                                        .child(icon(
                                            AppIcon::RiCloseLine,
                                            16.0,
                                            hsla(tokens.text_secondary),
                                        )),
                                ),
                        ),
                )
        });
        v_flex()
            .absolute()
            .top(r(16.0))
            .left_0()
            .w_full()
            .gap(r(8.0))
            .items_center()
            .children(cards)
    }
}

fn host_for(window: &Window, cx: &App) -> Option<Entity<ToastHost>> {
    let id = window.window_handle().window_id();
    cx.try_global::<Hosts>()?.0.get(&id)?.upgrade()
}

/// Shows a toast in `window`. Returns its id, or `None` if the window has no [`ToastHost`].
pub fn show(window: &Window, cx: &mut App, spec: ToastSpec) -> Option<u64> {
    let Some(host) = host_for(window, cx) else {
        log::error!("A toast was requested in a window without a ToastHost");
        return None;
    };
    Some(host.update(cx, |host, cx| host.show(spec, cx)))
}

/// Starts dismissing toast `id` (the React `dismissToast`).
pub fn dismiss(window: &Window, cx: &mut App, id: u64) {
    if let Some(host) = host_for(window, cx) {
        host.update(cx, |host, cx| host.dismiss(id, cx));
    }
}
