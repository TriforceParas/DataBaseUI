//! The themed select: a button that opens a list of options anchored to it, with keyboard control
//! on the button itself.

use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{
    displayed, key_action, menu_placement, move_active, KeyAction, Rect, SelectKey, SelectOption,
};
use crate::actions::popup;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::transition::Transition;
use crate::ui::{easing, r};

type OnChange = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub struct ThemedSelect {
    id: SharedString,
    options: Vec<SelectOption>,
    value: String,
    on_change: OnChange,
    disabled: bool,
    compact: bool,
    /// Long labels lose their start ("…/folder/file.db") and show in full on hover.
    truncate_start: bool,
    open: bool,
    active: usize,
    focus: FocusHandle,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// See `MenuButton`: a press that closes the menu must not be followed by it reopening.
    closed_by_press: Option<std::time::Instant>,
    skip_click: bool,
    caret: Transition,
    /// Drop-down / fold-up animation of the option list.
    presence: crate::ui::presence::Presence,
}

impl ThemedSelect {
    pub fn new(
        id: impl Into<SharedString>,
        options: Vec<SelectOption>,
        value: impl Into<String>,
        on_change: impl Fn(&str, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            value: value.into(),
            on_change: Rc::new(on_change),
            disabled: false,
            compact: false,
            truncate_start: false,
            open: false,
            active: 0,
            focus: cx.focus_handle(),
            trigger_bounds: Rc::new(Cell::new(Bounds::default())),
            closed_by_press: None,
            skip_click: false,
            caret: Transition::new(std::time::Duration::from_millis(120), easing::ease, 0.0),
            presence: crate::ui::presence::Presence::new(crate::ui::presence::DROPDOWN),
        }
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// For values whose end matters most, such as file paths: a label that does not fit is cut at
    /// the start, and hovering the select shows it whole.
    pub fn truncate_start(mut self) -> Self {
        self.truncate_start = true;
        self
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// Gives the trigger keyboard focus (what a click or Tab does).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    #[doc(hidden)]
    pub fn close_for_test(&mut self, cx: &mut Context<Self>) {
        self.set_open(false, cx);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    pub fn set_options(&mut self, options: Vec<SelectOption>, cx: &mut Context<Self>) {
        self.options = options;
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.set_open(false, cx);
        }
        cx.notify();
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.active = self
            .options
            .iter()
            .position(|o| o.value == self.value)
            .unwrap_or(0);
        self.set_open(true, cx);
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        let (now, reduce) = (cx.background_executor().now(), cx.reduce_motion());
        if open {
            self.presence.show(now, reduce);
        } else {
            self.presence.hide(now, reduce);
        }
        self.caret
            .set_target(if open { 1.0 } else { 0.0 }, cx.background_executor().now());
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A list that is fading out has already closed.
        if !self.open {
            return;
        }
        let Some(option) = self.options.get(index) else {
            return;
        };
        if option.disabled {
            return;
        }
        let value = option.value.clone();
        let on_change = self.on_change.clone();
        self.set_open(false, cx);
        window.focus(&self.focus, cx);
        // After this update ends: handlers write the value back into this select.
        window.defer(cx, move |window, cx| on_change(&value, window, cx));
    }
}

impl ThemedSelect {
    fn on_key(&mut self, key: SelectKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
            return;
        }
        let has_active = self.options.get(self.active).is_some();
        match key_action(key, self.open, has_active) {
            KeyAction::Open => self.open(cx),
            KeyAction::Close => {
                // Escape and Tab only close: the key goes on (Tab still moves focus).
                self.set_open(false, cx);
                cx.propagate();
            }
            KeyAction::Move(direction) => {
                self.active = move_active(&self.options, self.active, direction);
                cx.notify();
            }
            KeyAction::Choose => {
                let active = self.active;
                self.choose(active, window, cx);
            }
        }
    }
}

impl Render for ThemedSelect {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let now = cx.background_executor().now();
        if self.caret.is_animating(now) {
            window.request_animation_frame();
        }
        let focused = self.focus.is_focused(window);
        let label = displayed(&self.options, &self.value)
            .map(|i| self.options[i].label.clone())
            .unwrap_or_else(|| "Select an option".to_string());
        let hover_border = t.accent_primary.mix(55.0, t.border_color);
        let bounds_cell = self.trigger_bounds.clone();
        let (pad_y, pad_l, pad_r, bg) = if self.compact {
            (6.4, 11.2, 28.8, t.input_bg)
        } else {
            (12.0, 12.0, 40.0, t.bg_tertiary)
        };

        let trigger = div()
            .id(SharedString::from(format!("{}-trigger", self.id)))
            .track_focus(&self.focus)
            .tab_stop(true)
            .relative()
            .w_full()
            .min_w_0()
            .pt(r(pad_y))
            .pb(r(pad_y))
            .pl(r(pad_l))
            .pr(r(pad_r))
            .border_1()
            .border_color(hsla(if focused {
                t.accent_primary
            } else {
                t.border_color
            }))
            .rounded(r(6.0))
            .bg(hsla(bg))
            .text_color(hsla(t.text_primary))
            .text_size(r(14.4))
            .line_height(relative(1.35))
            .when(self.disabled, |el| el.opacity(0.58).cursor_not_allowed())
            .when(!self.disabled, |el| {
                el.cursor_pointer()
                    .hover(move |style| style.border_color(hsla(hover_border)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            this.skip_click = this.closed_by_press.take().is_some_and(|t| {
                                t.elapsed() < std::time::Duration::from_millis(100)
                            });
                        }),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        if std::mem::take(&mut this.skip_click) {
                            // The press that began this click already closed the list.
                        } else if this.open {
                            this.set_open(false, cx);
                        } else {
                            window.focus(&this.focus, cx);
                            this.open(cx);
                        }
                    }))
            })
            .when(focused && !self.disabled, |el| {
                // CSS `outline: 2px solid accent 45%; outline-offset: 1px`, drawn outside the box.
                el.child(
                    div()
                        .absolute()
                        .top(r(-4.0))
                        .left(r(-4.0))
                        .right(r(-4.0))
                        .bottom(r(-4.0))
                        .rounded(r(8.0))
                        .border_2()
                        .border_color(hsla(t.accent_primary.with_alpha(0.45))),
                )
            })
            .key_context(crate::keymap::context::PICKER)
            .on_action(cx.listener(|this, _: &popup::SelectNext, window, cx| {
                this.on_key(SelectKey::Next, window, cx)
            }))
            .on_action(cx.listener(|this, _: &popup::SelectPrevious, window, cx| {
                this.on_key(SelectKey::Previous, window, cx)
            }))
            .on_action(cx.listener(|this, _: &popup::Confirm, window, cx| {
                this.on_key(SelectKey::Confirm, window, cx)
            }))
            .on_action(cx.listener(|this, _: &popup::Cancel, window, cx| {
                this.on_key(SelectKey::Close, window, cx)
            }))
            .on_action(cx.listener(|this, _: &popup::Dismiss, window, cx| {
                this.on_key(SelectKey::Close, window, cx)
            }))
            .when(
                self.truncate_start && self.options.iter().any(|o| o.value == self.value),
                {
                    let full = label.clone();
                    move |el| {
                        el.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(full.clone())
                                .build(window, cx)
                        })
                    }
                },
            )
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .map(|el| {
                        if self.truncate_start {
                            el.text_ellipsis_start()
                        } else {
                            el.text_ellipsis()
                        }
                    })
                    .child(label),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(r(12.0))
                    .flex()
                    .items_center()
                    .child(
                        svg()
                            .path("app-art/select-caret.svg")
                            .size(r(11.0))
                            .text_color(hsla(t.text_secondary))
                            .with_transformation(Transformation::rotate(radians(
                                PI * self.caret.level(now),
                            ))),
                    ),
            )
            .child(
                canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );

        let now = cx.background_executor().now();
        self.presence.keep_animating(now, window);
        let level = self.presence.level(now);
        let menu = self.presence.is_visible(now).then(|| {
            let trigger_bounds = self.trigger_bounds.get();
            let viewport = window.viewport_size();
            let placement = menu_placement(
                Rect {
                    left: f32::from(trigger_bounds.origin.x),
                    top: f32::from(trigger_bounds.origin.y),
                    width: f32::from(trigger_bounds.size.width),
                    height: f32::from(trigger_bounds.size.height),
                },
                (f32::from(viewport.width), f32::from(viewport.height)),
                self.options.len(),
                self.compact,
            );
            let (opt_py, opt_px) = if self.compact {
                (7.2, 9.6)
            } else {
                (9.6, 11.2)
            };
            let truncate_start = self.truncate_start;
            let options = self.options.iter().enumerate().map(|(i, option)| {
                let selected = option.value == self.value;
                let active = i == self.active && !option.disabled;
                let enabled = !option.disabled;
                div()
                    .id(("select-option", i))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(r(12.0))
                    .py(r(opt_py))
                    .px(r(opt_px))
                    .rounded(r(5.0))
                    .text_size(r(13.76))
                    .line_height(relative(1.3))
                    .text_color(hsla(if selected {
                        t.accent_primary
                    } else {
                        t.text_primary
                    }))
                    .when(selected, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .when(active, |el| el.bg(hsla(t.bg_tertiary)))
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .hover(move |style| style.bg(hsla(t.bg_tertiary)))
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.active != i {
                                    this.active = i;
                                    cx.notify();
                                }
                            }))
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.choose(i, window, cx)),
                            )
                    })
                    .when(!enabled, |el| el.opacity(0.5).cursor_not_allowed())
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .map(|el| {
                                if truncate_start {
                                    el.text_ellipsis_start()
                                } else {
                                    el.text_ellipsis()
                                }
                            })
                            .child(option.label.clone()),
                    )
                    .when(selected, |el| el.child(div().flex_none().child("✓")))
            });
            let list = div()
                .id(SharedString::from(format!("{}-list", self.id)))
                .w(px(placement.width))
                .max_h(px(placement.max_height))
                .overflow_y_scroll()
                .p(r(4.8))
                .border_1()
                .border_color(hsla(t.border_color))
                .rounded(r(7.0))
                .bg(hsla(t.bg_secondary))
                .shadow(vec![BoxShadow {
                    color: gpui_kit::black().opacity(0.35),
                    offset: point(px(0.), px(12.)),
                    blur_radius: px(30.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .occlude()
                .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if !trigger_bounds.contains(&event.position) {
                        this.closed_by_press = Some(std::time::Instant::now());
                        this.set_open(false, cx);
                    }
                }))
                .children(options);
            deferred(
                anchored()
                    .position(point(px(placement.left), px(placement.top)))
                    .anchor(Anchor::TopLeft)
                    .child(
                        crate::ui::presence::drop_style(
                            div(),
                            level,
                            placement.top < f32::from(trigger_bounds.origin.y),
                        )
                        .child(list),
                    ),
            )
            .with_priority(300)
        });
        div()
            .relative()
            .w_full()
            .min_w_0()
            .child(trigger)
            .children(menu)
    }
}
