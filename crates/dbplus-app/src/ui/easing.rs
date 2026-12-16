//! CSS-style timing functions (`cubic-bezier`, `ease`, …) for the app's animations.

/// CSS `cubic-bezier(x1, y1, x2, y2)`: maps time progress `x` (0..1) to value progress.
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
        if sample_x(mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    sample_y(0.5 * (lo + hi))
}

/// CSS `ease`.
pub fn ease(x: f32) -> f32 {
    bezier(0.25, 0.1, 0.25, 1.0, x)
}

/// CSS `ease-out`.
pub fn ease_out(x: f32) -> f32 {
    bezier(0.0, 0.0, 0.58, 1.0, x)
}

/// CSS `ease-in`: starts slowly and speeds up (things leaving).
pub fn ease_in(x: f32) -> f32 {
    bezier(0.42, 0.0, 1.0, 1.0, x)
}

/// CSS `ease-in-out`.
pub fn ease_in_out(x: f32) -> f32 {
    bezier(0.42, 0.0, 0.58, 1.0, x)
}

/// `cubic-bezier(0.2, 0.8, 0.2, 1)`, the curve dialogs, menus and loaders use.
pub fn rise(x: f32) -> f32 {
    bezier(0.2, 0.8, 0.2, 1.0, x)
}

/// Progress of a one-shot CSS animation with `delay` and `duration` (seconds), fill mode `both`:
/// the first frame is held during the delay and the last frame after the end.
pub fn delayed(elapsed: f32, delay: f32, duration: f32, ease: fn(f32) -> f32) -> f32 {
    ease(((elapsed - delay) / duration).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for f in [ease, ease_out, ease_in_out, rise] {
            assert!(f(0.0).abs() < 1e-4);
            assert!((f(1.0) - 1.0).abs() < 1e-4);
            assert_eq!(f(-1.0), 0.0);
            assert_eq!(f(2.0), 1.0);
        }
    }

    #[test]
    fn ease_in_out_is_point_symmetric() {
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-3);
        assert!((ease_in_out(0.25) + ease_in_out(0.75) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn curves_never_go_backwards() {
        for f in [ease, ease_out, ease_in_out, rise] {
            let mut previous = 0.0;
            for i in 0..=100 {
                let value = f(i as f32 / 100.0);
                assert!(value + 1e-4 >= previous);
                previous = value;
            }
        }
    }

    #[test]
    fn delayed_holds_both_ends() {
        assert_eq!(delayed(0.0, 0.12, 0.26, rise), 0.0);
        assert_eq!(delayed(0.12, 0.12, 0.26, rise), 0.0);
        assert_eq!(delayed(10.0, 0.12, 0.26, rise), 1.0);
        let mid = delayed(0.25, 0.12, 0.26, rise);
        assert!(mid > 0.5 && mid < 1.0);
    }

    #[test]
    fn curves_match_known_css_values() {
        // CSS `ease` at the midpoint is ~0.8024; `ease-out` decelerates but stays above linear.
        assert!((ease(0.5) - 0.8024).abs() < 0.005);
        assert!(ease_out(0.5) > 0.5 && ease_out(0.5) < ease(0.5));
        assert!(
            rise(0.25) > 0.6,
            "the dialog curve covers most of its distance early"
        );
    }
}
