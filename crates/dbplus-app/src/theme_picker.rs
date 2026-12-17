//! The theme picker: Light/Dark switch and a grid of theme cards, each with a miniature workspace
//! painted from the theme's real tokens. Picking a theme applies it everywhere and saves it to
//! preferences.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::update_settings;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::{self, Family, Mode};
use std::time::Duration;

use crate::ui::easing;
use crate::ui::hover_fade::{lerp, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub struct ThemePicker {
    mode: Mode,
    /// Width of the card grid (window px) as last laid out; decides how many columns fit.
    width: std::rc::Rc<std::cell::Cell<f32>>,
}

/// Narrowest a theme card gets (CSS px) before the grid drops a column, and the gap between them.
const CARD_MIN_WIDTH: f32 = 200.0;
const CARD_GAP: f32 = 16.0;

/// How many cards of at least `CARD_MIN_WIDTH` fit across `width` CSS px (at least one).
pub fn columns(width: f32) -> u16 {
    (((width + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor() as u16).max(1)
}

impl ThemePicker {
    pub fn new(cx: &App) -> Self {
        Self {
            mode: cx.global::<AppTheme>().0.mode,
            width: Default::default(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The Light/Dark switch: keeps the same family when it has a variant for the new mode.
    pub fn switch_mode(&mut self, next: Mode, cx: &mut Context<Self>) {
        if next == self.mode {
            return;
        }
        self.mode = next;
        let current = cx.global::<AppTheme>().0.id.clone();
        if let Some(target) = theme::switch_mode(&current, next) {
            self.set_theme(&target, cx);
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = theme::resolve(id).id.clone();
        update_settings(cx, |prefs| prefs.theme = id);
        cx.notify();
    }
}

/// A miniature of the workspace (sidebar, toolbar, grid rows) in the theme's colours.
fn thumbnail(id: &str) -> impl IntoElement {
    let t = &theme::resolve(id).tokens;
    let line = |w: f32, color, opacity: f32| {
        div()
            .h(r(4.0))
            .w(relative(w))
            .rounded(r(2.0))
            .bg(color)
            .opacity(opacity)
    };
    h_flex()
        .w_full()
        .h(r(82.0))
        .overflow_hidden()
        .rounded(r(9.0))
        .bg(hsla(t.bg_primary))
        .child(
            v_flex()
                .w(relative(0.32))
                .h_full()
                .gap(r(7.0))
                .px(r(10.0))
                .py(r(12.0))
                .bg(hsla(t.bg_secondary))
                .border_r_1()
                .border_color(hsla(t.border_color))
                .child(line(0.7, hsla(t.text_muted), 0.55))
                .child(line(0.55, hsla(t.accent_primary), 0.85))
                .child(line(0.62, hsla(t.text_muted), 0.55))
                .child(line(0.45, hsla(t.text_muted), 0.55)),
        )
        .child(
            v_flex()
                .flex_1()
                .h_full()
                .gap(r(7.0))
                .p(r(12.0))
                .child(
                    div()
                        .h(r(6.0))
                        .w(relative(0.46))
                        .mb(r(2.0))
                        .rounded(r(3.0))
                        .bg(hsla(t.accent_primary)),
                )
                .child(line(0.78, hsla(t.text_secondary), 0.6))
                .child(line(0.58, hsla(t.text_muted), 0.55))
                .child(
                    v_flex()
                        .mt_auto()
                        .gap(r(3.0))
                        .children([1.0, 0.6, 1.0].map(|o| {
                            div()
                                .h(r(7.0))
                                .rounded(r(2.0))
                                .bg(hsla(t.bg_tertiary))
                                .opacity(o)
                        })),
                ),
        )
}

impl Render for ThemePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let measured = self.width.get() / (f32::from(window.rem_size()) / 16.0);
        // Three columns until the grid has been measured once.
        let cols = if measured > 1.0 { columns(measured) } else { 3 };
        let (width, me) = (self.width.clone(), cx.entity_id());
        let current_id = cx.global::<AppTheme>().0.id.clone();
        let current_base = theme::get(&current_id).map(|d| theme::base_name(&d.name));
        let families: Vec<Family> = theme::families_in(self.mode);
        let mode = self.mode;
        let accent = hsla(t.accent_primary);
        let option = |value: Mode, label: &'static str, glyph: AppIcon| {
            let active = mode == value;
            let color = if active {
                hsla(t.text_primary)
            } else {
                hsla(t.text_secondary)
            };
            h_flex()
                .id(label)
                .items_center()
                .gap(r(6.0))
                .px(r(14.0))
                .py(r(6.0))
                .rounded(r(999.0))
                .text_size(r(13.44))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(active, |el| {
                    // `.modeActive`: `0 1px 3px rgb(0 0 0 / 0.14)`.
                    el.bg(hsla(t.bg_secondary))
                        .shadow(vec![crate::ui::shadow::drop(1.0, 3.0, 0.0, 0.14)])
                })
                .on_click(cx.listener(move |this, _, _, cx| this.switch_mode(value, cx)))
                // TR-09: `.modeOption` colour 0.15 s (the icon follows `currentColor`).
                .hover_fade(Duration::from_millis(150), easing::ease, move |h, d| {
                    let color = lerp(color, hsla(t.text_primary), h);
                    d.text_color(color)
                        .child(icon(glyph, 15.0, color))
                        .child(label)
                })
        };
        v_flex()
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .justify_between()
                    .gap(r(24.0))
                    .mb(r(28.0))
                    .child(div().flex_1().min_w_0().child(crate::workspace::preferences::section_header(
                        &t,
                        "Themes",
                        "Pick a theme. Themes with light and dark variants follow the mode switch.",
                    )))
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .p(r(3.0))
                            .rounded(r(999.0))
                            .bg(hsla(t.bg_tertiary))
                            .border_1()
                            .border_color(hsla(t.border_color))
                            .child(option(Mode::Light, "Light", AppIcon::RiSunLine))
                            .child(option(Mode::Dark, "Dark", AppIcon::RiMoonLine)),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(r(8.0))
                    .mb(r(14.0))
                    .text_size(r(14.72))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hsla(t.text_primary))
                    .child(if mode == Mode::Light { "Light themes" } else { "Dark themes" })
                    .child(
                        div()
                            .px(r(7.0))
                            .py(r(1.0))
                            .rounded(r(999.0))
                            .bg(hsla(t.bg_tertiary))
                            .text_size(r(11.52))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(hsla(t.text_secondary))
                            .child(families.len().to_string()),
                    ),
            )
            .child(div().w_full().relative().child(
                // Measures the grid; a changed width lays the cards out again next frame.
                canvas(
                    move |bounds, _, cx| {
                        let next = f32::from(bounds.size.width);
                        if (width.replace(next) - next).abs() > 0.5 {
                            cx.defer(move |cx| cx.notify(me));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            ).child(div().w_full().grid().grid_cols(cols).gap_x(r(CARD_GAP)).gap_y(r(22.0)).children(families.into_iter().map(|family| {
                let target = match mode {
                    Mode::Light => family.light.clone(),
                    Mode::Dark => family.dark.clone(),
                }
                .unwrap_or_default();
                let active = current_base.as_deref() == Some(family.name.as_str());
                let border = if active { accent } else { hsla(t.border_color) };
                let name_color = if active { hsla(t.text_primary) } else { hsla(t.text_secondary) };
                let click_target = target.clone();
                v_flex()
                    .id(SharedString::from(family.name.clone()))
                    .group("card")
                    .min_w_0()
                    .items_center()
                    .gap(r(10.0))
                    .cursor_pointer()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .p(r(3.0))
                            .rounded(r(12.0))
                            .border_1()
                            .border_color(border)
                            .when(active, |el| el.shadow(vec![BoxShadow {
                                color: accent,
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(0.0),
                                spread_radius: px(2.0),
                                inset: false,
                            }]))
                            .group_hover("card", |s| s.border_color(hsla(t.accent_primary.mix(45.0, t.border_color))).top(px(-1.0)))
                            .child(thumbnail(&target))
                            .when(active, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(r(9.0))
                                        .right(r(9.0))
                                        .size(r(20.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(r(10.0))
                                        .bg(accent)
                                        .child(icon(AppIcon::RiCheckLine, 13.0, gpui_kit::white())),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(r(13.76))
                            .text_color(name_color)
                            .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(family.name.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_theme(&click_target, cx)))
            }))))
    }
}

#[cfg(test)]
mod tests {
    use super::columns;

    #[test]
    fn the_grid_keeps_cards_at_least_their_minimum_width() {
        assert_eq!(columns(100.0), 1);
        assert_eq!(columns(415.0), 1);
        assert_eq!(columns(416.0), 2);
        assert_eq!(columns(700.0), 3);
        assert_eq!(columns(920.0), 4);
    }
}
