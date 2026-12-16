//! The tag dialog (port of `TagManager.tsx`): name, 11 preset colours, a custom colour, and
//! Create / Save. The browser's native colour picker has no GPUI counterpart, so the custom
//! swatch opens a hex field instead.

use dbplus_core::models::{Connection, Tag};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{check_is_dark, current_database, PRESET_COLORS};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub enum TagDialogEvent {
    Saved,
    Cancelled,
}

impl EventEmitter<TagDialogEvent> for TagDialog {}

pub struct TagDialog {
    edit: Option<Tag>,
    connection: Connection,
    name: Entity<InputState>,
    hex: Entity<InputState>,
    color: String,
    custom: bool,
    error: String,
    saving: bool,
}

impl TagDialog {
    pub fn new(
        edit: Option<Tag>,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let color = edit
            .as_ref()
            .map_or("#3b82f6".to_string(), |t| t.color.clone());
        let custom = edit
            .as_ref()
            .is_some_and(|t| !PRESET_COLORS.contains(&t.color.as_str()));
        let name_value = edit.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        let name = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Tag Name");
            s.set_value(name_value, window, cx);
            s
        });
        let hex_value = color.clone();
        let hex = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("#RRGGBB");
            s.set_value(hex_value, window, cx);
            s
        });
        cx.subscribe(&hex, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                if value.len() == 7 && Color::parse(&value).is_some() {
                    this.color = value.to_lowercase();
                    this.custom = true;
                    cx.notify();
                }
            }
        })
        .detach();
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(window, cx);
            }
        })
        .detach();
        name.update(cx, |s, cx| s.focus(window, cx));
        Self {
            edit,
            connection,
            name,
            hex,
            color,
            custom,
            error: String::new(),
            saving: false,
        }
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn color(&self) -> &str {
        &self.color
    }

    pub fn pick_preset(&mut self, color: &str, cx: &mut Context<Self>) {
        self.color = color.to_string();
        self.custom = false;
        cx.notify();
    }

    pub fn set_name_for_test(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let name = self.name.read(cx).value().to_string();
        if name.trim().is_empty() {
            self.error = "Invalid tag name or color".into();
            cx.notify();
            return;
        }
        self.saving = true;
        let backend = cx.global::<Services>().backend.clone();
        let color = self.color.clone();
        let task = match &self.edit {
            Some(tag) => {
                let id = tag.id;
                backend.call(move |s| async move {
                    dbplus_core::ops::tag::update_tag(&s, id, name, color).await
                })
            }
            None => {
                let (id, db) = (self.connection.id, current_database(&self.connection));
                backend.call(move |s| async move {
                    dbplus_core::ops::tag::create_tag(&s, name, color, Some(id), db)
                        .await
                        .map(|_| ())
                })
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(()) => cx.emit(TagDialogEvent::Saved),
                    Err(error) => {
                        this.error = error;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

impl Render for TagDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let editing = self.edit.is_some();
        let selected_ring = |on: bool| {
            if on {
                gpui_kit::white()
            } else {
                gpui_kit::transparent_black()
            }
        };
        let swatches = PRESET_COLORS.iter().map(|&c| {
            let on = self.color == c && !self.custom;
            div()
                .id(SharedString::from(format!("swatch-{c}")))
                .size(r(36.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(hsla(Color::parse(c).expect("preset colour")))
                .border_2()
                .border_color(selected_ring(on))
                .when(on, |el| {
                    el.shadow(vec![BoxShadow {
                        color: accent,
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(0.0),
                        spread_radius: px(2.0),
                        inset: false,
                    }])
                })
                .cursor_pointer()
                .when(on, |el| {
                    el.child(icon(
                        AppIcon::RiCheckLine,
                        18.0,
                        if check_is_dark(c) {
                            gpui_kit::black()
                        } else {
                            gpui_kit::white()
                        },
                    ))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.pick_preset(c, cx)))
        });
        let custom_color = Color::parse(&self.color).map(hsla).unwrap_or(accent);
        v_flex()
            .id("tag-dialog")
            .min_w(r(300.0))
            .gap(r(8.0))
            .p(r(16.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .mb(r(16.0))
                    .child(
                        div()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if editing {
                                "Edit Tag"
                            } else {
                                "Create New Tag"
                            }),
                    )
                    .child(
                        div()
                            .id("tag-close")
                            .cursor_pointer()
                            .child(icon(AppIcon::RiCloseLine, 18.0, hsla(t.text_secondary)))
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(TagDialogEvent::Cancelled)),
                            ),
                    ),
            )
            .child(
                div()
                    .px(r(12.0))
                    .py(r(8.0))
                    .rounded(r(4.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.input_bg))
                    .text_size(r(14.4))
                    .child(Input::new(&self.name).appearance(false).bordered(false)),
            )
            .child(
                v_flex()
                    .mt(r(16.0))
                    .child(
                        div()
                            .text_size(r(14.4))
                            .text_color(hsla(t.text_secondary))
                            .child("Color:"),
                    )
                    .child(
                        div()
                            .mt(r(10.0))
                            .grid()
                            .grid_cols(4)
                            .gap(r(12.0))
                            .children(swatches)
                            .child(
                                div()
                                    .id("swatch-custom")
                                    .size(r(36.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(if self.custom {
                                        custom_color
                                    } else {
                                        hsla(Color::parse("#a855f7").expect("colour"))
                                    })
                                    .border_2()
                                    .border_color(selected_ring(self.custom))
                                    .cursor_pointer()
                                    .child(icon(
                                        if self.custom {
                                            AppIcon::RiCheckLine
                                        } else {
                                            AppIcon::RiPencilLine
                                        },
                                        if self.custom { 18.0 } else { 16.0 },
                                        gpui_kit::white(),
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.custom = true;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(self.custom, |el| {
                        el.child(
                            div()
                                .mt(r(10.0))
                                .px(r(12.0))
                                .py(r(8.0))
                                .rounded(r(4.0))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .bg(hsla(t.input_bg))
                                .text_size(r(14.4))
                                .child(Input::new(&self.hex).appearance(false).bordered(false)),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap(r(8.0))
                    .mt(r(16.0))
                    .child(
                        div()
                            .id("tag-cancel")
                            .flex_1()
                            .flex()
                            .justify_center()
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(4.0))
                            .border_1()
                            .border_color(hsla(t.border_color))
                            .cursor_pointer()
                            .child("Cancel")
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(TagDialogEvent::Cancelled)),
                            ),
                    )
                    .child(
                        div()
                            .id("tag-save")
                            .flex_1()
                            .flex()
                            .justify_center()
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(4.0))
                            .bg(accent)
                            .text_color(gpui_kit::white())
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            // TR-12: `.addButton` background 0.2 s.
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                move |h, d| {
                                    crate::ui::hover_fade::bg_towards(d, hsla(t.accent_hover), h)
                                },
                            )
                            .child(if editing {
                                "Save Changes"
                            } else {
                                "Create Tag"
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .when(!self.error.is_empty(), |el| {
                el.child(
                    div()
                        .mt(r(8.0))
                        .text_size(r(12.8))
                        .text_color(hsla(t.error))
                        .child(self.error.clone()),
                )
            })
    }
}
