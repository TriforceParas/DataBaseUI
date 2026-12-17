//! Box shadows and the remaining design tokens of `vars.css` (TOK-06). GPUI's `.shadow_sm()` /
//! `.shadow_md()` are Tailwind's values, not the app's, so views use these instead.

use gpui_kit::{point, px, BoxShadow, Hsla};

/// `0 <y>px <blur>px <spread>px rgb(0 0 0 / <alpha>)`.
pub fn drop(y: f32, blur: f32, spread: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: alpha,
        },
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// `--shadow-sm`: `0 1px 2px 0 rgb(0 0 0 / 0.05)`.
pub fn sm() -> Vec<BoxShadow> {
    vec![drop(1.0, 2.0, 0.0, 0.05)]
}

/// `--shadow-md`: `0 4px 6px -1px rgb(0 0 0 / 0.1)`.
pub fn md() -> Vec<BoxShadow> {
    vec![drop(4.0, 6.0, -1.0, 0.1)]
}

/// `--shadow-lg`: `0 10px 15px -3px rgb(0 0 0 / 0.1)`.
pub fn lg() -> Vec<BoxShadow> {
    vec![drop(10.0, 15.0, -3.0, 0.1)]
}

/// `--shadow-xl`: `0 20px 40px -8px rgb(0 0 0 / 0.3)`.
pub fn xl() -> Vec<BoxShadow> {
    vec![drop(20.0, 40.0, -8.0, 0.3)]
}

/// `--spacing-*` in CSS px.
pub const SPACING_XS: f32 = 4.0;
pub const SPACING_SM: f32 = 8.0;
pub const SPACING_MD: f32 = 16.0;
pub const SPACING_LG: f32 = 24.0;
pub const SPACING_XL: f32 = 32.0;

/// `--radius-*` in CSS px.
pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 8.0;
pub const RADIUS_LG: f32 = 12.0;

#[cfg(test)]
mod tests {
    #[test]
    fn tokens_match_vars_css() {
        let xl = super::xl().remove(0);
        assert_eq!(f32::from(xl.offset.y), 20.0);
        assert_eq!(f32::from(xl.blur_radius), 40.0);
        assert_eq!(f32::from(xl.spread_radius), -8.0);
        assert!((xl.color.a - 0.3).abs() < 1e-6);
        assert_eq!(super::md().remove(0).spread_radius, gpui_kit::px(-1.0));
    }
}
