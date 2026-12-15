//! The on-screen part of the dialog service (port of `Dialogs.tsx` + `Dialogs.module.css`).
//!
//! Every window mounts one [`DialogHost`] as the last child of its root, then any code with
//! access to that window can `await` [`alert`], [`confirm`] or [`typed_confirm`].

use std::future::Future;
use std::time::Instant;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::queue::{DialogKind, DialogOptions, DialogQueue, InitialFocus};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::{easing, r};

const FADE_SECS: f32 = 0.12;
const RISE_SECS: f32 = 0.16;

/// Entrance progress `(backdrop fade, card rise)` after `elapsed` seconds, both 0..=1.
fn entrance(elapsed: f32) -> (f32, f32) {
    (
        easing::ease_out(elapsed / FADE_SECS),
        easing::rise(elapsed / RISE_SECS),
    )
}

pub struct DialogHost {
    queue: DialogQueue,
    /// What had focus before the first dialog opened; restored when the queue empties.
    restore_focus: Option<FocusHandle>,
    /// The dialog the widgets below were built for.
    shown: Option<u64>,
    /// When the current dialog appeared, for the entrance animation.
    shown_at: Option<Instant>,
    typed: Option<Entity<InputState>>,
    typed_text: String,
    cancel_focus: FocusHandle,
    confirm_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl DialogHost {
    /// Creates the host for `window` and registers it so the free functions can find it.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ui::per_window::register::<Self>(window, cx);
        // A closed window cancels whatever was still waiting on it.
        let release = cx.on_release(|host, _| host.queue.cancel_all());
        Self {
            queue: DialogQueue::default(),
            restore_focus: None,
            shown: None,
            shown_at: None,
            typed: None,
            typed_text: String::new(),
            cancel_focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
            _subscriptions: vec![release],
        }
    }

    /// The dialog on screen: its title and, for a typed confirmation, the text it expects.
    pub fn showing(&self) -> Option<(String, Option<String>)> {
        self.queue.front().map(|request| {
            let expected = match &request.kind {
                super::queue::DialogKind::Typed { expected } => Some(expected.clone()),
                _ => None,
            };
            (request.options.title.clone(), expected)
        })
    }

    /// Answers the dialog on screen as its buttons would: a typed confirmation is only accepted
    /// with the expected text. Returns whether a dialog was settled.
    pub fn answer(
        &mut self,
        confirm: bool,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(request) = self.queue.front() else {
            return false;
        };
        if confirm && !request.can_confirm(typed) {
            return false;
        }
        let id = request.id;
        self.settle(id, confirm, window, cx);
        true
    }

    fn settle(&mut self, id: u64, result: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.settle(id, result) {
            self.shown = None;
            self.typed = None;
            self.typed_text.clear();
            if self.queue.is_empty() {
                if let Some(handle) = self.restore_focus.take() {
                    window.focus(&handle, cx);
                }
            }
            cx.notify();
        }
    }

    /// Builds the widgets for a dialog that just reached the front and focuses its first control.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.queue.front() else {
            return;
        };
        if self.shown == Some(request.id) {
            return;
        }
        let id = request.id;
        let initial = request.initial_focus();
        if self.restore_focus.is_none() {
            self.restore_focus = window.focused(cx);
        }
        let is_typed = matches!(request.kind, DialogKind::Typed { .. });
        self.shown = Some(id);
        self.shown_at = Some(Instant::now());
        self.typed_text.clear();
        self.typed = None;
        self._subscriptions.truncate(1);
        if is_typed {
            let input = cx.new(|cx| InputState::new(window, cx));
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |this, input, event, window, cx| match event {
                    InputEvent::Change => {
                        this.typed_text = input.read(cx).value().to_string();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        let can = this
                            .queue
                            .front()
                            .is_some_and(|req| req.can_confirm(&this.typed_text));
                        if can {
                            this.settle(id, true, window, cx);
                        }
                    }
                    _ => {}
                },
            );
            self._subscriptions.push(subscription);
            self.typed = Some(input);
        }
        match initial {
            InitialFocus::Input => {
                if let Some(input) = &self.typed {
                    let handle = input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
            }
            InitialFocus::Cancel => window.focus(&self.cancel_focus, cx),
            InitialFocus::Confirm => window.focus(&self.confirm_focus, cx),
        }
    }

    fn cycle_focus(&self, backwards: bool, window: &mut Window, cx: &mut App) {
        let Some(request) = self.queue.front() else {
            return;
        };
        let mut order: Vec<FocusHandle> = Vec::new();
        if let Some(input) = &self.typed {
            order.push(input.read(cx).focus_handle(cx));
        }
        if request.has_cancel_button() {
            order.push(self.cancel_focus.clone());
        }
        order.push(self.confirm_focus.clone());
        let current = order.iter().position(|handle| handle.is_focused(window));
        let next = match (current, backwards) {
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
            (None, false) => 0,
            (None, true) => order.len() - 1,
        };
        window.focus(&order[next], cx);
    }
}

fn brightened(color: Color, factor: f32) -> Color {
    let scale = |channel: u8| (f32::from(channel) * factor).round().min(255.0) as u8;
    Color {
        r: scale(color.r),
        g: scale(color.g),
        b: scale(color.b),
        a: color.a,
    }
}

impl Render for DialogHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let Some(request) = self.queue.front() else {
            return div().into_any_element();
        };
        let elapsed = self
            .shown_at
            .map_or(f32::MAX, |at| at.elapsed().as_secs_f32());
        let (fade, rise) = if cx.reduce_motion() {
            (1.0, 1.0)
        } else {
            entrance(elapsed)
        };
        if elapsed < RISE_SECS.max(FADE_SECS) && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        let tokens = *cx.global::<AppTheme>().tokens();
        let id = request.id;
        let danger = request.options.danger;
        let can_confirm = request.can_confirm(&self.typed_text);
        let title = request.options.title.clone();
        let message = request.options.message.clone();
        let confirm_label = request.confirm_label().to_string();
        let cancel_label = request.cancel_label().to_string();
        let has_cancel = request.has_cancel_button();
        let expected = match &request.kind {
            DialogKind::Typed { expected } => Some(expected.clone()),
            _ => None,
        };

        let accent = if danger {
            tokens.error
        } else {
            tokens.accent_primary
        };
        let icon_color = if danger {
            tokens.error
        } else {
            tokens.accent_primary
        };

        let cancel_focused = self.cancel_focus.is_focused(window);
        let confirm_focused = self.confirm_focus.is_focused(window);
        let confirm_hover = brightened(accent, 1.08);
        let border_hover = tokens.accent_primary.mix(55.0, tokens.border_color);

        let cancel_button = has_cancel.then(|| {
            focus_ring(
                cancel_focused,
                tokens.accent_primary,
                div()
                    .id(("dialog-cancel", id))
                    .track_focus(&self.cancel_focus)
                    .h(r(32.0))
                    .px(r(14.0))
                    .flex()
                    .items_center()
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(hsla(tokens.border_color))
                    .bg(hsla(tokens.bg_primary))
                    .text_color(hsla(tokens.text_primary))
                    .text_size(r(13.44))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(move |style| style.border_color(hsla(border_hover)))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.settle(id, false, window, cx)),
                    )
                    .child(cancel_label),
            )
        });

        let confirm_button =
            focus_ring(
                confirm_focused,
                tokens.accent_primary,
                div()
                    .id(("dialog-confirm", id))
                    .track_focus(&self.confirm_focus)
                    .h(r(32.0))
                    .px(r(14.0))
                    .flex()
                    .items_center()
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(hsla(accent))
                    .bg(hsla(accent))
                    .text_color(gpui_kit::white())
                    .text_size(r(13.44))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(can_confirm, |el| {
                        el.cursor_pointer()
                            .hover(move |style| {
                                style
                                    .bg(hsla(confirm_hover))
                                    .border_color(hsla(confirm_hover))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.settle(id, true, window, cx)
                            }))
                    })
                    .when(!can_confirm, |el| el.opacity(0.5).cursor_not_allowed())
                    .child(confirm_label),
            );

        let typed_block = expected.as_ref().map(|expected| {
            let input_focused = self
                .typed
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window));
            v_flex()
                .mt(r(14.0))
                .gap(r(6.0))
                .text_color(hsla(tokens.text_secondary))
                .text_size(r(12.8))
                .child(
                    h_flex()
                        .gap(r(4.0))
                        .child("Type")
                        .child(
                            div()
                                .px(r(5.0))
                                .py(r(1.0))
                                .rounded(r(4.0))
                                .bg(hsla(tokens.bg_tertiary))
                                .text_color(hsla(tokens.text_primary))
                                .font_family(crate::ui::fonts::code(cx))
                                .child(expected.clone()),
                        )
                        .child("to continue"),
                )
                .when_some(self.typed.clone(), |el, input| {
                    el.child(
                        div()
                            .h(r(34.0))
                            .px(r(10.0))
                            .flex()
                            .items_center()
                            .rounded(r(6.0))
                            .border_1()
                            .border_color(hsla(if input_focused {
                                tokens.accent_primary
                            } else {
                                tokens.border_color
                            }))
                            .when(input_focused, |el| {
                                el.shadow(vec![BoxShadow {
                                    color: hsla(tokens.accent_primary.with_alpha(0.2)),
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(0.),
                                    spread_radius: px(3.),
                                    inset: false,
                                }])
                            })
                            .bg(hsla(tokens.input_bg))
                            .text_color(hsla(tokens.text_primary))
                            .text_size(r(13.6))
                            .font_family(crate::ui::fonts::code(cx))
                            .child(
                                Input::new(&input)
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false),
                            ),
                    )
                })
        });

        let dialog = v_flex()
            .id(("dialog", id))
            .w(r(440.0))
            .max_w_full()
            .bg(hsla(tokens.bg_secondary))
            .border_1()
            .border_color(hsla(tokens.border_color))
            .rounded(r(12.0))
            .shadow(vec![BoxShadow {
                color: gpui_kit::black().opacity(0.3),
                offset: point(px(0.), px(24.)),
                blur_radius: px(60.),
                spread_radius: px(0.),
                inset: false,
            }])
            .text_color(hsla(tokens.text_primary))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        cx.stop_propagation();
                        this.settle(id, false, window, cx);
                    }
                    "tab" => {
                        cx.stop_propagation();
                        this.cycle_focus(event.keystroke.modifiers.shift, window, cx);
                    }
                    "enter" | "space" => {
                        // The focused button acts; the typed input handles its own Enter.
                        if this.cancel_focus.is_focused(window) {
                            this.settle(id, false, window, cx);
                        } else if this.confirm_focus.is_focused(window)
                            && this
                                .queue
                                .front()
                                .is_some_and(|req| req.can_confirm(&this.typed_text))
                        {
                            this.settle(id, true, window, cx);
                        }
                    }
                    _ => {}
                }
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(r(10.0))
                    .pt(r(18.0))
                    .px(r(20.0))
                    .child(
                        div()
                            .size(r(32.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(hsla(icon_color.with_alpha(0.14)))
                            .text_color(hsla(icon_color))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("!"),
                    )
                    .child(
                        div()
                            .text_size(r(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .child(
                v_flex()
                    .pt(r(12.0))
                    .pr(r(20.0))
                    .pb(r(4.0))
                    .pl(r(62.0))
                    .when(!message.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(hsla(tokens.text_secondary))
                                .text_size(r(14.08))
                                .line_height(relative(1.5))
                                .child(message),
                        )
                    })
                    .children(typed_block),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(r(8.0))
                    .p(r(18.0))
                    .px(r(20.0))
                    .children(cancel_button)
                    .child(confirm_button),
            );

        div()
            .id(("dialog-backdrop", id))
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .p(r(16.0))
            .bg(gpui_kit::black().opacity(0.5))
            .occlude()
            .opacity(fade)
            .child(dialog.opacity(rise).mt(px(6.0 * (1.0 - rise))))
            .into_any_element()
    }
}

/// CSS `outline: 2px solid accent; outline-offset: 2px` for keyboard focus: a ring drawn outside
/// the control without affecting layout.
fn focus_ring(focused: bool, accent: Color, content: impl IntoElement) -> impl IntoElement {
    div().relative().child(content).when(focused, |el| {
        el.child(
            div()
                .absolute()
                .top(r(-4.0))
                .left(r(-4.0))
                .right(r(-4.0))
                .bottom(r(-4.0))
                .rounded(r(10.0))
                .border_2()
                .border_color(hsla(accent)),
        )
    })
}

fn host_for(window: &Window, cx: &App) -> Option<Entity<DialogHost>> {
    crate::ui::per_window::lookup::<DialogHost>(window, cx)
}

fn enqueue(
    window: &Window,
    cx: &mut App,
    kind: DialogKind,
    options: DialogOptions,
) -> impl Future<Output = bool> {
    let receiver = match host_for(window, cx) {
        Some(host) => Some(host.update(cx, |host, cx| {
            let receiver = host.queue.push(kind, options);
            cx.notify();
            receiver
        })),
        None => {
            log::error!("A dialog was requested in a window without a DialogHost");
            None
        }
    };
    async move {
        match receiver {
            Some(receiver) => receiver.await.unwrap_or(false),
            None => false,
        }
    }
}

/// An informational message with one OK button.
pub fn alert(window: &Window, cx: &mut App, options: DialogOptions) -> impl Future<Output = ()> {
    let result = enqueue(window, cx, DialogKind::Alert, options);
    async move {
        result.await;
    }
}

/// A yes/no question. Resolves `true` only when confirmed.
pub fn confirm(
    window: &Window,
    cx: &mut App,
    options: DialogOptions,
) -> impl Future<Output = bool> {
    enqueue(window, cx, DialogKind::Confirm, options)
}

/// A confirmation that requires typing `expected` exactly (for example a production connection name).
pub fn typed_confirm(
    window: &Window,
    cx: &mut App,
    options: DialogOptions,
    expected: impl Into<String>,
) -> impl Future<Output = bool> {
    enqueue(
        window,
        cx,
        DialogKind::Typed {
            expected: expected.into(),
        },
        options,
    )
}

#[cfg(test)]
mod tests {
    use super::entrance;

    #[test]
    fn the_card_starts_hidden_and_the_backdrop_finishes_first() {
        assert_eq!(entrance(0.0), (0.0, 0.0));
        let (fade, rise) = entrance(0.12);
        assert!(
            (fade - 1.0).abs() < 1e-3,
            "the 120 ms backdrop fade is complete"
        );
        assert!(rise < 1.0, "the 160 ms card is still rising");
        assert_eq!(entrance(1.0), (1.0, 1.0));
    }
}
