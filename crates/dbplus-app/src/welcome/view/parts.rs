//! Styling helpers of the welcome screen: the "more" button, logo tiles, shadows, the hero card.

use super::*;

/// Look of a "more" (⋮ / …) icon button.
pub(super) struct MoreStyle {
    pub(super) glyph: AppIcon,
    pub(super) size: f32,
    pub(super) color: Color,
    pub(super) hover_bg: Color,
    pub(super) hover_fg: Color,
    pub(super) button: f32,
    pub(super) radius: f32,
    /// Row buttons stay invisible until the row is hovered or the menu is open.
    pub(super) hidden_until_hover: bool,
}

pub(super) fn more_trigger(style: MoreStyle) -> impl Fn(bool) -> AnyElement {
    move |open| {
        let MoreStyle {
            glyph,
            size,
            color,
            hover_bg,
            hover_fg,
            button,
            radius,
            hidden_until_hover,
        } = style;
        let el = div()
            .size(r(button))
            .flex()
            .items_center()
            .justify_center()
            .rounded(r(radius))
            .when(open, |el| el.bg(hsla(hover_bg)))
            .hover(move |s| s.bg(hsla(hover_bg)))
            .child(icon(glyph, size, hsla(if open { hover_fg } else { color })));
        if hidden_until_hover {
            el.opacity(if open { 1.0 } else { 0.0 })
                .group_hover("welcome-row", |s| s.opacity(1.0))
                .into_any_element()
        } else {
            el.into_any_element()
        }
    }
}

pub(super) fn logo_tile(engine: Engine, large: bool) -> Div {
    let (size, glyph, radius) = if large {
        (64.0, 34.0, 18.0)
    } else {
        (30.0, 18.0, 8.0)
    };
    let shadow = if large {
        vec![inset_ring(), drop_shadow(4.0, 14.0, 0.22)]
    } else {
        vec![inset_ring()]
    };
    div()
        .size(r(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(radius))
        .bg(hsla(Color::parse("#f8fafc").expect("valid colour")))
        .shadow(shadow)
        .child(db_icon::db_icon(engine, glyph, None))
}

pub(super) fn inset_ring() -> BoxShadow {
    BoxShadow {
        color: gpui_kit::black().opacity(0.06),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: true,
    }
}

pub(super) fn drop_shadow(y: f32, blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: gpui_kit::black().opacity(alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

pub(super) fn hero_name_size(narrow: bool) -> f32 {
    if narrow {
        28.0
    } else {
        36.0
    }
}

/// The card (`.hero`): rounded 22 px, border, production tint.
pub(super) fn hero_shell(t: &crate::theme::Tokens, production: bool) -> Div {
    let border = if production {
        t.error.mix(45.0, t.border_color)
    } else {
        t.border_color
    };
    div()
        .relative()
        .overflow_hidden()
        .p(r(30.0))
        .px(r(32.0))
        .bg(hsla(t.bg_secondary))
        .border_1()
        .border_color(hsla(border))
        .rounded(r(22.0))
        .when(production, |el| {
            el.shadow(vec![BoxShadow {
                color: hsla(t.error.with_alpha(0.07)),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(4.),
                inset: false,
            }])
        })
}
