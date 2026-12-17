//! Small shared buttons of the workspace chrome (`iconBtn`, `outlineBtn`, vertical divider).

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use crate::theme::gpui_theme::hsla;
use crate::theme::Tokens;
use crate::ui::easing;
use crate::ui::hover_fade::{fade_in, lerp, Fade, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub(crate) fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

/// TR-01: `.iconBtn` / `.outlineBtn` fade their hover colours over 80 ms `ease-out`.
pub const NAV_HOVER: std::time::Duration = std::time::Duration::from_millis(80);

/// `.iconBtn`: 26 px square, 4 px radius, tertiary background on hover.
pub fn icon_button(
    t: &Tokens,
    id: impl Into<ElementId>,
    glyph: AppIcon,
    size: f32,
    tooltip: &'static str,
) -> Fade {
    icon_button_with(t, id, icon(glyph, size, hsla(t.text_primary)), tooltip)
}

/// An icon button around any content (rotating refresh icon, custom glyphs).
pub fn icon_button_with(
    t: &Tokens,
    id: impl Into<ElementId>,
    content: impl IntoElement,
    tooltip: &'static str,
) -> Fade {
    let hover = hsla(t.bg_tertiary);
    div()
        .id(id)
        .size(r(26.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(r(4.0))
        .text_color(hsla(t.text_primary))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(tip(tooltip))
        .child(content)
        .hover_fade(NAV_HOVER, easing::ease_out, move |h, d| {
            d.bg(fade_in(hover, h))
        })
}

/// `.outlineBtn`: 28 px tall, 1 px border, 4 px radius.
pub fn outline_button(t: &Tokens, id: impl Into<ElementId>, tooltip: &'static str) -> Fade {
    let hover = hsla(t.bg_tertiary);
    let (border, border_hover) = (hsla(t.border_color), hsla(t.accent_primary));
    div()
        .id(id)
        .h(r(28.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(r(12.0))
        .rounded(r(4.0))
        .border_1()
        .text_color(hsla(t.text_primary))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(tip(tooltip))
        .hover_fade(NAV_HOVER, easing::ease_out, move |h, d| {
            d.bg(fade_in(hover, h))
                .border_color(lerp(border, border_hover, h))
        })
}

/// `.verticalDivider`: 1 × 20 px.
pub fn vertical_divider(t: &Tokens, margin_x: f32) -> Div {
    div()
        .w(px(1.0))
        .h(r(20.0))
        .flex_none()
        .mx(r(margin_x))
        .bg(hsla(t.border_color))
}
