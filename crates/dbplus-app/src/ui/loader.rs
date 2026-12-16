//! Blocking loader (port of `FullscreenLoader.tsx`, `LoadingBadge.tsx` and their CSS): a dimmed
//! backdrop with a card holding a spinner ring around a tinted tile, a database cylinder whose
//! bands light up top to bottom, a message and an optional detail line. The diagram variant (two
//! tables whose link draws itself) replaces the Tauri app's separate processing window (G-08,
//! `ScreenshotProgress.tsx`).

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::easing;
use super::{r, spinner};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Tokens;

/// Seconds a loader waits before appearing, so quick operations never flash it.
pub const APPEAR_DELAY: f32 = 0.12;
const BACKDROP_FADE: f32 = 0.18;
const CARD_RISE: f32 = 0.26;
const BAND_PERIOD: f32 = 1.5;
const BAND_DIM: f32 = 0.3;
const LINK_PERIOD: f32 = 1.6;
/// Dash length of the diagram link in icon units (24 per icon), as in the CSS.
const LINK_DASH: f32 = 14.0;

/// Opacity of a cylinder band at `elapsed` seconds. Each band cycles dim -> bright (at 40%) -> dim,
/// each interval eased on its own, and is held dim until its own start `delay` has passed.
pub fn band_opacity(elapsed: f32, delay: f32) -> f32 {
    if elapsed < delay {
        return BAND_DIM;
    }
    let phase = ((elapsed - delay) % BAND_PERIOD) / BAND_PERIOD;
    if phase < 0.4 {
        BAND_DIM + (1.0 - BAND_DIM) * easing::ease_in_out(phase / 0.4)
    } else {
        1.0 - (1.0 - BAND_DIM) * easing::ease_in_out((phase - 0.4) / 0.6)
    }
}

/// `(drawn length in icon units, opacity)` of the diagram link at `elapsed` seconds: it draws
/// itself (0-55%), fades (55-85%) and stays hidden until the cycle repeats (`link-draw`).
pub fn link_draw(elapsed: f32) -> (f32, f32) {
    let phase = (elapsed.max(0.0) % LINK_PERIOD) / LINK_PERIOD;
    if phase < 0.55 {
        (LINK_DASH * easing::ease_in_out(phase / 0.55), 1.0)
    } else if phase < 0.85 {
        (LINK_DASH, 1.0 - easing::ease_in_out((phase - 0.55) / 0.3))
    } else {
        (LINK_DASH, 0.0)
    }
}

/// The diagram icon: two tables and the `M7 10v7.5h6` link between them, drawn up to its
/// animated length.
pub fn diagram_icon(size: f32, color: Hsla, elapsed: f32, reduce_motion: bool) -> impl IntoElement {
    let (drawn, opacity) = if reduce_motion {
        (LINK_DASH, 1.0)
    } else {
        link_draw(elapsed)
    };
    let unit = size / 24.0;
    let stroke = 1.8;
    let down = drawn.min(7.5);
    let across = (drawn - 7.5).clamp(0.0, 6.0);
    // Round caps: each segment extends half a stroke past its ends.
    let segment = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(r((x - stroke / 2.0) * unit))
            .top(r((y - stroke / 2.0) * unit))
            .w(r((w + stroke) * unit))
            .h(r((h + stroke) * unit))
            .rounded_full()
            .bg(color)
    };
    div()
        .relative()
        .size(r(size))
        .child(
            svg()
                .path("app-art/loader-diagram-base.svg")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .text_color(color),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .opacity(opacity)
                .when(drawn > 0.0, |el| el.child(segment(7.0, 10.0, 0.0, down)))
                .when(across > 0.0, |el| el.child(segment(7.0, 17.5, across, 0.0))),
        )
}

/// `(backdrop opacity, card opacity, card rise 0..1)` after `elapsed` seconds since it was shown.
pub fn entrance(elapsed: f32) -> (f32, f32, f32) {
    let fade = easing::delayed(elapsed, APPEAR_DELAY, BACKDROP_FADE, easing::ease_out);
    let rise = easing::delayed(elapsed, APPEAR_DELAY, CARD_RISE, easing::rise);
    (fade, rise, rise)
}

/// The cylinder icon: a static outline plus three bands that pulse with staggered delays.
pub fn database_icon(
    size: f32,
    color: Hsla,
    elapsed: f32,
    reduce_motion: bool,
) -> impl IntoElement {
    let layer = |path: &'static str, opacity: f32| {
        svg()
            .path(path)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .text_color(color)
            .opacity(opacity)
    };
    let band = |index: usize| {
        if reduce_motion {
            0.7
        } else {
            band_opacity(elapsed, 0.2 * index as f32)
        }
    };
    div()
        .relative()
        .size(r(size))
        .child(layer("app-art/loader-db-base.svg", 1.0))
        .child(layer("app-art/loader-db-band-1.svg", band(0)))
        .child(layer("app-art/loader-db-band-2.svg", band(1)))
        .child(layer("app-art/loader-db-band-3.svg", band(2)))
}

/// The spinner ring around a tinted tile holding `icon` (`LoadingBadge`).
pub fn loading_badge(size: f32, tokens: &Tokens, icon: impl IntoElement) -> impl IntoElement {
    let tile_bg = tokens.accent_primary.mix(12.0, tokens.bg_secondary);
    div()
        .relative()
        .flex_none()
        .size(r(size))
        .flex()
        .items_center()
        .justify_center()
        .text_color(hsla(tokens.accent_primary))
        .child(div().absolute().top_0().left_0().child(spinner::spinner(
            size,
            Some(2.5),
            hsla(tokens.accent_primary),
        )))
        .child(
            div()
                .size(r(size * 0.7))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(hsla(tile_bg))
                .child(icon),
        )
}

/// What the loader shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoaderSpec {
    pub message: String,
    pub detail: Option<String>,
    pub icon: LoaderIcon,
}

/// The picture in the loader's badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoaderIcon {
    #[default]
    Database,
    /// Two tables and a link: the schema diagram is being saved as an image.
    Diagram,
}

impl LoaderSpec {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: None,
            icon: LoaderIcon::Database,
        }
    }

    pub fn icon(mut self, icon: LoaderIcon) -> Self {
        self.icon = icon;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl Default for LoaderSpec {
    fn default() -> Self {
        Self::new("Processing...")
    }
}

/// Per-window host. `set(window, cx, Some(spec))` shows the loader, `None` hides it.
pub struct LoaderHost {
    spec: Option<LoaderSpec>,
    shown_at: Option<std::time::Instant>,
}

impl LoaderHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        super::per_window::register::<Self>(window, cx);
        Self {
            spec: None,
            shown_at: None,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.spec.is_some()
    }

    fn set(&mut self, spec: Option<LoaderSpec>, now: std::time::Instant, cx: &mut Context<Self>) {
        match (&self.spec, &spec) {
            (None, Some(_)) => self.shown_at = Some(now),
            (_, None) => self.shown_at = None,
            _ => {}
        }
        self.spec = spec;
        cx.notify();
    }
}

/// Shows (`Some`) or hides (`None`) the blocking loader of `window`.
pub fn set(window: &Window, cx: &mut App, spec: Option<LoaderSpec>) {
    match super::per_window::lookup::<LoaderHost>(window, cx) {
        Some(host) => {
            let now = cx.background_executor().now();
            host.update(cx, |host, cx| host.set(spec, now, cx));
        }
        None => log::error!("A loader was requested in a window without a LoaderHost"),
    }
}

impl Render for LoaderHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(spec), Some(shown_at)) = (self.spec.clone(), self.shown_at) else {
            return div().into_any_element();
        };
        let reduce = cx.reduce_motion();
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(shown_at)
            .as_secs_f32();
        // The bands keep pulsing for as long as the loader is up.
        if !reduce {
            window.request_animation_frame();
        }
        let (backdrop, card_opacity, rise) = if reduce {
            (1.0, 1.0, 1.0)
        } else {
            entrance(elapsed)
        };
        let t = *cx.global::<AppTheme>().tokens();
        let border = t.accent_primary.mix(18.0, t.border_color);

        let card = v_flex()
            .w(r(340.0))
            .max_w_full()
            .items_center()
            .gap(r(18.0))
            .pt(r(28.0))
            .px(r(28.0))
            .pb(r(26.0))
            .bg(hsla(t.bg_secondary))
            .border_1()
            .border_color(hsla(border))
            .rounded(r(16.0))
            .opacity(card_opacity)
            .mt(px(8.0 * (1.0 - rise)))
            .shadow(vec![
                BoxShadow {
                    color: gpui_kit::black().opacity(0.32),
                    offset: point(px(0.), px(24.)),
                    blur_radius: px(60.),
                    spread_radius: px(0.),
                    inset: false,
                },
                BoxShadow {
                    // `inset 0 1px 0 rgb(255 255 255 / 0.05)`: a highlight along the top edge.
                    color: gpui_kit::white().opacity(0.05),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: true,
                },
            ])
            .child(loading_badge(68.0, &t, {
                let (size, color) = (68.0 * 0.7 * 0.5, hsla(t.accent_primary));
                match spec.icon {
                    LoaderIcon::Database => {
                        database_icon(size, color, elapsed, reduce).into_any_element()
                    }
                    LoaderIcon::Diagram => {
                        diagram_icon(size, color, elapsed, reduce).into_any_element()
                    }
                }
            }))
            .child(
                v_flex()
                    .items_center()
                    .gap(r(4.0))
                    .child(
                        div()
                            .text_size(r(15.68))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hsla(t.text_primary))
                            .child(spec.message),
                    )
                    .children(spec.detail.map(|detail| {
                        div()
                            .text_size(r(12.8))
                            .line_height(relative(1.45))
                            .text_color(hsla(t.text_secondary))
                            .child(detail)
                    })),
            );

        div()
            .id("fullscreen-loader")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(r(16.0))
            .bg(gpui_kit::black().opacity(0.52 * backdrop))
            .occlude()
            .child(card)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{band_opacity, entrance, link_draw, BAND_DIM, LINK_DASH};

    #[test]
    fn the_diagram_link_draws_fades_and_repeats() {
        assert_eq!(link_draw(0.0), (0.0, 1.0));
        let (half, _) = link_draw(0.44);
        assert!(half > 0.0 && half < LINK_DASH);
        assert_eq!(link_draw(0.88), (LINK_DASH, 1.0), "fully drawn at 55%");
        let (_, fading) = link_draw(1.12);
        assert!(fading > 0.0 && fading < 1.0);
        assert_eq!(link_draw(1.5).1, 0.0, "hidden before the next cycle");
        assert_eq!(link_draw(1.6), (0.0, 1.0), "repeats");
    }

    #[test]
    fn bands_wait_for_their_delay_then_pulse() {
        assert_eq!(
            band_opacity(0.1, 0.2),
            BAND_DIM,
            "held dim before its delay"
        );
        assert_eq!(band_opacity(0.2, 0.2), BAND_DIM);
        let peak = band_opacity(0.2 + 0.4 * 1.5, 0.2);
        assert!(
            (peak - 1.0).abs() < 1e-3,
            "brightest at 40% of the cycle, got {peak}"
        );
        assert!(
            (band_opacity(0.2 + 1.5, 0.2) - BAND_DIM).abs() < 1e-3,
            "dim again after a full cycle"
        );
    }

    #[test]
    fn bands_stay_between_dim_and_bright() {
        for i in 0..300 {
            let v = band_opacity(i as f32 / 100.0, 0.4);
            assert!((BAND_DIM - 1e-4..=1.0 + 1e-4).contains(&v), "{v}");
        }
    }

    #[test]
    fn the_loader_never_flashes_for_fast_operations() {
        assert_eq!(entrance(0.0), (0.0, 0.0, 0.0));
        assert_eq!(
            entrance(0.12),
            (0.0, 0.0, 0.0),
            "still invisible when the delay ends"
        );
        let (fade, card, _) = entrance(0.30);
        assert!(
            (fade - 1.0).abs() < 1e-3,
            "backdrop fully in 180 ms after the delay"
        );
        assert!(card < 1.0 || (card - 1.0).abs() < 1e-3);
        assert_eq!(entrance(5.0), (1.0, 1.0, 1.0));
    }
}
