//! Shared look-and-feel helpers used by every window.

pub mod assets;
pub mod buttons;
pub mod db_icon;
pub mod easing;
pub mod fonts;
pub mod form;
pub mod hover_fade;
pub mod keys;
#[rustfmt::skip]
pub mod icon_names;
pub mod loader;
pub mod motion;
pub mod per_window;
pub mod refresh_spin;
pub mod shadow;
pub mod spinner;
pub mod transition;

use gpui_kit::{rems, svg, Hsla, IntoElement, ParentElement as _, Rems, Styled as _};

use icon_names::AppIcon;

/// CSS pixels as rems. The React app is laid out in px against a 16 px root, and the window
/// rem size is `16 * zoom`, so sizing in `r(px)` makes every view scale with Ctrl +/-.
pub fn r(px: f32) -> Rems {
    rems(px / 16.0)
}

/// A glyph drawn at `size` CSS px in `color` (the React icons take their colour from `currentColor`).
pub fn icon(icon: AppIcon, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(icon.path())
        .size(r(size))
        .flex_none()
        .text_color(color)
}

/// The custom (non react-icons) glyphs of `assets/icons.tsx`, in `currentColor` form.
pub const SCHEMA_GLYPH: &str = "app-art/schema.svg";

/// The schema-diagram glyph (`Icons.Schema`, 24 px viewBox, stroke 2.5).
pub fn schema_icon(size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(SCHEMA_GLYPH)
        .size(r(size))
        .flex_none()
        .text_color(color)
}

/// The welcome-screen brand mark: an accent rounded tile with the white database-plus glyph
/// (`WelcomeScreen.tsx`, 48 px viewBox, 12 px corner radius).
pub fn brand_mark(size: f32, accent: Hsla) -> impl IntoElement {
    gpui_kit::div()
        .size(r(size))
        .flex_none()
        .rounded(r(size * 0.25))
        .bg(accent)
        .child(
            svg()
                .path("app-art/brand-mark.svg")
                .size_full()
                .text_color(gpui_kit::white()),
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn custom_art_is_embedded() {
        use gpui_kit::AssetSource as _;
        for path in [
            super::SCHEMA_GLYPH,
            "app-art/brand-mark.svg",
            "app-art/menu-check.svg",
            "app-art/menu-chevron.svg",
        ] {
            let bytes = crate::ui::assets::Assets
                .load(path)
                .unwrap()
                .unwrap_or_else(|| panic!("{path} missing"));
            assert!(
                String::from_utf8_lossy(&bytes).starts_with("<svg"),
                "{path}"
            );
        }
    }

    #[test]
    fn sixteen_px_is_one_rem() {
        assert_eq!(super::r(16.0), gpui_kit::rems(1.0));
        assert_eq!(super::r(8.0), gpui_kit::rems(0.5));
    }
}
