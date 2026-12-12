//! The app's single loading indicator (port of `Spinner.tsx` + `Spinner.module.css`): viewBox 50,
//! r 20, a faint full ring and an arc that grows to about three quarters, then lets its tail catch
//! up, while the whole thing turns once per 1.4 s.

use std::f32::consts::TAU;

use gpui_kit::*;

use super::easing;

const PERIOD: f32 = 1.4;
const RADIUS: f32 = 20.0;
const VIEWBOX: f32 = 50.0;

/// Where the animation is at time `t` (0..1 of the period).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerFrame {
    /// Visible arc length, in viewBox units (the circumference is about 125.7).
    pub dash: f32,
    /// SVG `stroke-dashoffset`: negative values move the arc forward along the ring.
    pub offset: f32,
    /// Rotation of the whole spinner, radians.
    pub rotation: f32,
}

/// The `spinner-dash` keyframes (0%: 1,150 / 0; 50%: 90,150 / -35; 100%: 90,150 / -124). Each
/// interval is eased on its own, as CSS does, not across the whole cycle.
pub fn frame(t: f32) -> SpinnerFrame {
    let t = t.rem_euclid(1.0);
    let (dash, offset) = if t < 0.5 {
        let e = easing::ease_in_out(t / 0.5);
        (1.0 + 89.0 * e, -35.0 * e)
    } else {
        let e = easing::ease_in_out((t - 0.5) / 0.5);
        (90.0, -35.0 - 89.0 * e)
    };
    SpinnerFrame {
        dash,
        offset,
        rotation: t * TAU,
    }
}

/// Reduced motion: no rotation, a static 60-unit arc.
pub fn static_frame() -> SpinnerFrame {
    SpinnerFrame {
        dash: 60.0,
        offset: 0.0,
        rotation: 0.0,
    }
}

/// Ring thickness in px when the caller does not give one.
pub fn default_thickness(size: f32) -> f32 {
    (size / 10.0).max(1.75)
}

fn point_on(center: Point<Pixels>, radius: f32, angle: f32) -> Point<Pixels> {
    point(
        center.x + px(radius * angle.cos()),
        center.y + px(radius * angle.sin()),
    )
}

fn stroke(width: f32, round: bool) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: if round { LineCap::Round } else { LineCap::Butt },
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

/// A spinner `size` CSS px wide drawn in `color` (it follows the text colour in React). `thickness`
/// is the ring width in CSS px; `None` uses the default proportional weight.
pub fn spinner(size_px: f32, thickness: Option<f32>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let size = f32::from(bounds.size.width);
            let scale = size / VIEWBOX;
            let width = thickness.map_or_else(|| default_thickness(size), |t| t * size / size_px);
            let radius = RADIUS * scale;
            let circumference = TAU * RADIUS;
            let center = bounds.center();
            let animate = !cx.reduce_motion();
            let state = if animate {
                window.request_animation_frame();
                frame(
                    cx.background_executor()
                        .now()
                        .duration_since(epoch())
                        .as_secs_f32()
                        / PERIOD,
                )
            } else {
                static_frame()
            };

            let mut track = stroke(width, false);
            track.move_to(point_on(center, radius, 0.0));
            for i in 1..=64 {
                track.line_to(point_on(center, radius, TAU * i as f32 / 64.0));
            }
            track.close();
            if let Ok(path) = track.build() {
                window.paint_path(path, color.opacity(0.18));
            }

            let start = state.rotation + (-state.offset / circumference) * TAU;
            let sweep = (state.dash / circumference) * TAU;
            let mut arc = stroke(width, true);
            arc.move_to(point_on(center, radius, start));
            for i in 1..=48 {
                arc.line_to(point_on(center, radius, start + sweep * i as f32 / 48.0));
            }
            if let Ok(path) = arc.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(super::r(size_px))
}

fn epoch() -> std::time::Instant {
    use std::sync::OnceLock;
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    *EPOCH.get_or_init(std::time::Instant::now)
}

#[cfg(test)]
mod tests {
    use super::{default_thickness, frame, static_frame, RADIUS};
    use std::f32::consts::TAU;

    #[test]
    fn keyframes_hit_their_stops() {
        let start = frame(0.0);
        assert_eq!((start.dash, start.offset), (1.0, 0.0));
        let mid = frame(0.5);
        assert!((mid.dash - 90.0).abs() < 1e-3 && (mid.offset + 35.0).abs() < 1e-3);
        let end = frame(0.999_999);
        assert!((end.dash - 90.0).abs() < 1e-3 && (end.offset + 124.0).abs() < 0.01);
    }

    #[test]
    fn the_cycle_repeats_seamlessly_in_rotation() {
        assert_eq!(frame(0.0).rotation, frame(1.0).rotation);
        assert!((frame(0.25).rotation - TAU / 4.0).abs() < 1e-5);
    }

    #[test]
    fn the_arc_never_exceeds_three_quarters_of_the_ring() {
        let circumference = TAU * RADIUS;
        for i in 0..=100 {
            assert!(frame(i as f32 / 100.0).dash <= 90.0 + 1e-3);
        }
        assert!(90.0 / circumference > 0.7 && 90.0 / circumference < 0.75);
    }

    #[test]
    fn thickness_is_proportional_but_never_hairline() {
        assert_eq!(default_thickness(16.0), 1.75);
        assert_eq!(default_thickness(40.0), 4.0);
    }

    #[test]
    fn reduced_motion_is_a_still_arc() {
        let still = static_frame();
        assert_eq!((still.dash, still.rotation), (60.0, 0.0));
    }
}
