//! S-09: the hardest visuals from UI_PARITY_SPEC, painted by hand.
//!
//! * AN-06/07  Spinner (rotate + dash arc, per-interval ease-in-out like CSS keyframes)
//! * AN-03/04  Delayed fade + rise with `both` fill (CSS `animation-delay`)
//! * AN-09     Diagram "link draw" stroke-dash animation
//! * AN-11     Conic-gradient rotating border (GAP-01: GPUI has no conic gradient)
//! * WIN-08    Transparent undecorated always-on-top processing window

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

static START: OnceLock<Instant> = OnceLock::new();

pub fn elapsed() -> f32 {
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// Position within a repeating period, 0..1 (CSS `animation-iteration-count: infinite`).
pub fn phase(period: f32) -> f32 {
    (elapsed() % period) / period
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` timing function.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
    let sample_y = |t: f32| ((ay * t + by) * t + cy) * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if sample_x(mid) < x { lo = mid } else { hi = mid }
    }
    sample_y(0.5 * (lo + hi))
}

pub fn css_ease_in_out(x: f32) -> f32 {
    bezier(0.42, 0.0, 0.58, 1.0, x)
}

/// `cubic-bezier(0.2, 0.8, 0.2, 1)`, the curve used by dialogs and the loader.
pub fn css_rise(x: f32) -> f32 {
    bezier(0.2, 0.8, 0.2, 1.0, x)
}

/// Progress of a one-shot animation with `delay` and `duration`, fill `both`
/// (so it holds the first frame during the delay and the last frame after).
pub fn delayed(t_secs: f32, delay: f32, duration: f32, ease: impl Fn(f32) -> f32) -> f32 {
    ease(((t_secs - delay) / duration).clamp(0.0, 1.0))
}

fn pt(c: Point<Pixels>, r: f32, a: f32) -> Point<Pixels> {
    point(c.x + px(r * a.cos()), c.y + px(r * a.sin()))
}

fn stroke_path(width: f32, round: bool) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: if round { LineCap::Round } else { LineCap::Butt },
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

/// The app's single loading spinner: viewBox 50, r 20, rotate 1.4 s linear + dash arc 1.4 s.
pub fn spinner(size: f32, thickness: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.request_animation_frame();
            let t = phase(1.4);
            let scale = size / 50.0;
            let radius = 20.0 * scale;
            let circumference = TAU * 20.0; // user units
            let center = bounds.center();

            // Track: full circle at 18% opacity.
            let mut track = stroke_path(thickness, false);
            track.move_to(pt(center, radius, 0.0));
            for i in 1..=64 {
                track.line_to(pt(center, radius, TAU * i as f32 / 64.0));
            }
            track.close();
            if let Ok(path) = track.build() {
                window.paint_path(path, color.opacity(0.18));
            }

            // Arc: CSS keyframes 0% (1,150 / 0), 50% (90,150 / -35), 100% (90,150 / -124);
            // `ease-in-out` applies *per interval* in CSS, not across the whole cycle.
            let (dash, offset) = if t < 0.5 {
                let e = css_ease_in_out(t / 0.5);
                (1.0 + (90.0 - 1.0) * e, 0.0 + (-35.0 - 0.0) * e)
            } else {
                let e = css_ease_in_out((t - 0.5) / 0.5);
                (90.0, -35.0 + (-124.0 + 35.0) * e)
            };
            let spin = t * TAU; // spinner-rotate
            let start = spin + (-offset / circumference) * TAU;
            let sweep = (dash / circumference) * TAU;
            let mut arc = stroke_path(thickness, true);
            let steps = 48;
            arc.move_to(pt(center, radius, start));
            for i in 1..=steps {
                arc.line_to(pt(center, radius, start + sweep * i as f32 / steps as f32));
            }
            if let Ok(path) = arc.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(size))
}

/// `.changesBtnPending`: a 200x200 `conic-gradient(transparent, transparent, #f59e0b)` square
/// rotating once per 2 s behind a 1px inset mask. GPUI has no conic gradient, so the sweep is
/// painted as thin wedges whose alpha ramps from 0 (at 180°) to 1 (at 360°).
pub fn pending_changes_button(label: &'static str, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let bg = theme.secondary;
    let border = theme.border;
    div()
        .relative()
        .w(px(130.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    window.request_animation_frame();
                    let rot = phase(2.0) * TAU;
                    let center = bounds.center();
                    let amber = rgb(0xf59e0b);
                    const WEDGES: usize = 120;
                    for i in 0..WEDGES {
                        let a0 = TAU * i as f32 / WEDGES as f32;
                        let a1 = TAU * (i + 1) as f32 / WEDGES as f32;
                        let mid = 0.5 * (a0 + a1);
                        let alpha = if mid < PI { 0.0 } else { (mid - PI) / PI };
                        if alpha <= 0.0 {
                            continue;
                        }
                        let mut p = PathBuilder::fill();
                        p.move_to(center);
                        p.line_to(pt(center, 150.0, a0 + rot));
                        p.line_to(pt(center, 150.0, a1 + rot));
                        p.close();
                        if let Ok(path) = p.build() {
                            window.paint_path(path, Hsla::from(amber).opacity(alpha));
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(div().absolute().inset(px(1.0)).rounded(px(5.0)).bg(bg))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .child(label)
                .child(div().size(px(6.0)).rounded_full().bg(rgb(0xf59e0b))),
        )
}

/// A rounded-rect outline (the diagram icon's two tables).
fn rounded_rect(p: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    p.move_to(point(px(x + r), px(y)));
    p.line_to(point(px(x + w - r), px(y)));
    p.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(x + w), px(y + r)));
    p.line_to(point(px(x + w), px(y + h - r)));
    p.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(x + w - r), px(y + h)));
    p.line_to(point(px(x + r), px(y + h)));
    p.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(x), px(y + h - r)));
    p.line_to(point(px(x), px(y + r)));
    p.arc_to(point(px(r), px(r)), px(0.), false, true, point(px(x + r), px(y)));
    p.close();
}

/// The 24x24 diagram icon from `ScreenshotProgress.tsx`; the link path draws itself (AN-09).
fn diagram_icon(size: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.request_animation_frame();
            let s = size / 24.0;
            let o = bounds.origin;
            let map = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
            let stroke_w = 1.8 * (size / 24.0) * 0.5 * 2.0; // stroke-width 1.8 in a 24 viewBox
            for (x, y, w, h) in [(3.0, 3.0, 8.0, 7.0), (13.0, 14.0, 8.0, 7.0)] {
                let mut p = stroke_path(stroke_w * 0.5, true);
                let r = 1.5 * s;
                let (px0, py0) = (f32::from(o.x) + x * s, f32::from(o.y) + y * s);
                rounded_rect(&mut p, px0, py0, w * s, h * s, r);
                if let Ok(path) = p.build() {
                    window.paint_path(path, color);
                }
            }
            // link-draw: dasharray 14, dashoffset 14 -> 0 (0-55%) -> hold -> fade (55-85%) -> reset.
            let t = phase(1.6);
            let (draw, alpha) = if t < 0.55 {
                (css_ease_in_out(t / 0.55), 1.0)
            } else if t < 0.85 {
                (1.0, 1.0 - css_ease_in_out((t - 0.55) / 0.30))
            } else {
                (0.0, 0.0)
            };
            if alpha > 0.0 && draw > 0.0 {
                // Path "M7 10v7.5h6": 7.5 down then 6 right = 13.5 units; draw the first `draw*14` units.
                let mut remaining = draw * 14.0;
                let mut p = stroke_path(stroke_w * 0.5, true);
                p.move_to(map(7.0, 10.0));
                let down = remaining.min(7.5);
                p.line_to(map(7.0, 10.0 + down));
                remaining -= down;
                if remaining > 0.0 {
                    p.line_to(map(7.0 + remaining.min(6.0), 17.5));
                }
                if let Ok(path) = p.build() {
                    window.paint_path(path, color.opacity(alpha));
                }
            }
        },
    )
    .size(px(size))
}

/// `LoadingBadge`: spinner ring around a tinted tile holding the icon.
pub fn loading_badge(size: f32, color: Hsla, tile_bg: Hsla) -> impl IntoElement {
    div()
        .relative()
        .size(px(size))
        .child(div().absolute().size_full().child(spinner(size, 2.5, color)))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(size * 0.7))
                        .rounded_full()
                        .bg(tile_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(color)
                        .child(diagram_icon(size * 0.7 * 0.5, color)),
                ),
        )
}

/// The WIN-08 card: bg-secondary, accent-tinted 1px border, 14px radius, centred copy.
pub struct ProcessingCard;

impl Render for ProcessingCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        let theme = cx.theme();
        let accent: Hsla = theme.primary;
        let tile = theme.secondary.blend(accent.opacity(0.12));
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(18.0))
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border.blend(accent.opacity(0.22)))
            .rounded(px(14.0))
            .text_color(theme.foreground)
            .child(loading_badge(68.0, accent, tile))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().text_size(px(15.7)).font_weight(FontWeight::SEMIBOLD).child("Creating your diagram"))
                    .child(
                        div()
                            .text_size(px(12.8))
                            .text_color(theme.muted_foreground)
                            .child("Rendering tables and relationships to PNG."),
                    ),
            )
    }
}

pub fn open_processing_window(cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(400.), px(250.)), cx))),
        titlebar: None,
        kind: WindowKind::PopUp, // always on top
        is_resizable: false,
        is_movable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| ProcessingCard)).detach_and_log_err(cx);
}

/// Content of the "Visuals" tab: each hard visual next to its parity ID.
pub fn gallery(cx: &mut App, delay_card_t: f32) -> impl IntoElement {
    let theme = cx.theme();
    let accent: Hsla = theme.primary;
    // AN-03/04: backdrop fade 180ms and card rise 260ms, both delayed 120ms, fill both.
    let t = delay_card_t;
    let card_p = delayed(t, 0.12, 0.26, css_rise);
    let card = div()
        .w(px(220.0))
        .p_4()
        .rounded(px(16.0))
        .bg(theme.secondary)
        .border_1()
        .border_color(theme.border)
        .opacity(card_p)
        .mt(px(8.0 * (1.0 - card_p)))
        .child("loader card (delay 120ms, rise 260ms)");
    v_flex()
        .p_4()
        .gap_4()
        .child(h_flex().gap_6().items_center().child("AN-06/07 spinner").child(spinner(24.0, 2.4, accent)).child(spinner(68.0, 2.5, accent)))
        .child(h_flex().gap_6().items_center().child("AN-11 pending border").child(pending_changes_button("Changes 3", cx)))
        .child(h_flex().gap_6().items_center().child("AN-09 + LoadingBadge").child(loading_badge(68.0, accent, theme.secondary.blend(accent.opacity(0.12)))))
        .child(h_flex().gap_6().items_center().child("AN-03/04 delayed rise").child(card))
}

#[cfg(test)]
mod tests {
    use super::{css_ease_in_out, css_rise, delayed};

    #[test]
    fn bezier_endpoints_and_symmetry() {
        for f in [css_ease_in_out as fn(f32) -> f32, css_rise] {
            assert!(f(0.0).abs() < 1e-4);
            assert!((f(1.0) - 1.0).abs() < 1e-4);
        }
        // ease-in-out is point-symmetric about (0.5, 0.5)
        assert!((css_ease_in_out(0.5) - 0.5).abs() < 1e-3);
        assert!((css_ease_in_out(0.25) + css_ease_in_out(0.75) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn bezier_is_monotonic() {
        let mut prev = 0.0;
        for i in 0..=100 {
            let v = css_rise(i as f32 / 100.0);
            assert!(v + 1e-4 >= prev, "css_rise must not go backwards at {i}");
            prev = v;
        }
    }

    #[test]
    fn rise_is_front_loaded() {
        // cubic-bezier(.2,.8,.2,1) covers most of the distance early.
        assert!(css_rise(0.25) > 0.6);
    }

    #[test]
    fn delayed_fill_both() {
        // Before the delay: first frame held. After the end: last frame held.
        assert_eq!(delayed(0.0, 0.12, 0.26, css_rise), 0.0);
        assert_eq!(delayed(0.12, 0.12, 0.26, css_rise), 0.0);
        assert!((delayed(10.0, 0.12, 0.26, css_rise) - 1.0).abs() < 1e-4);
        let mid = delayed(0.12 + 0.13, 0.12, 0.26, css_rise);
        assert!(mid > 0.5 && mid < 1.0);
    }
}
