//! Labels and colours of the navbar's centre status (no UI).

use dbplus_core::ops::session::SessionHealth;

use crate::theme::Color;

/// Badge background per environment.
pub fn environment_color(environment: &str) -> Color {
    let hex = match environment {
        "development" => "#166534",
        "test" => "#6d28d9",
        "staging" => "#b45309",
        "production" => "#b91c1c",
        _ => "#166534",
    };
    Color::parse(hex).expect("valid colour constant")
}

pub fn health_label(health: Option<&SessionHealth>, reconnecting: bool) -> String {
    if reconnecting {
        "Reconnecting…".into()
    } else if health.is_some_and(|h| !h.healthy) {
        "Offline".into()
    } else if let Some(ms) = health.and_then(|h| h.latency_ms) {
        format!("{ms} ms")
    } else {
        "Connecting…".into()
    }
}

pub fn health_color(health: Option<&SessionHealth>, reconnecting: bool) -> Color {
    let hex = match health {
        Some(h) if !reconnecting => {
            if h.healthy {
                "#10b981"
            } else {
                "#ef4444"
            }
        }
        _ => "#f59e0b",
    };
    Color::parse(hex).expect("valid colour constant")
}

/// Tooltip of the status: `Disconnected: <message>` when unhealthy, otherwise the label.
pub fn health_title(health: Option<&SessionHealth>, reconnecting: bool) -> String {
    match health {
        Some(h) if !h.healthy => format!("Disconnected: {}", h.message),
        _ => health_label(health, reconnecting),
    }
}

pub fn status_tooltip(
    environment: &str,
    name: &str,
    read_only: bool,
    health_title: &str,
) -> String {
    format!(
        "{} • {}{} • {}",
        environment.to_uppercase(),
        name,
        if read_only { " • READ ONLY" } else { "" },
        health_title
    )
}

/// One turn of the pending-changes border sweep (`borderDataRotator`, 2 s linear, infinite).
pub const SWEEP_PERIOD: std::time::Duration = std::time::Duration::from_secs(2);

/// Rotation of the sweep, in degrees clockwise, `elapsed` after it started.
pub fn sweep_rotation(elapsed: std::time::Duration) -> f32 {
    let period = SWEEP_PERIOD.as_secs_f32();
    (elapsed.as_secs_f32() % period) / period * 360.0
}

/// Opacity of the amber sweep at a point of the border: `conic-gradient(transparent,
/// transparent, #f59e0b)` turned by `rotation`. `(dx, dy)` is the point relative to the button's
/// centre (y down); the gradient starts at the top and runs clockwise, transparent for the first
/// half turn and fading in to full amber over the second.
pub fn sweep_alpha(dx: f32, dy: f32, rotation: f32) -> f32 {
    let angle = dx.atan2(-dy).to_degrees();
    let local = (angle - rotation).rem_euclid(360.0) / 360.0;
    ((local - 0.5) * 2.0).clamp(0.0, 1.0)
}

/// The sweep's tail shape: stays bright near the head and falls off faster towards the end, so it
/// reads as a comet rather than an even smear.
pub fn comet_alpha(linear: f32) -> f32 {
    linear.clamp(0.0, 1.0).powf(1.8)
}

/// The pending-changes amber: the bright one on dark themes, a deeper one that keeps its contrast
/// on light backgrounds.
pub fn pending_amber(light: bool) -> crate::theme::Color {
    crate::theme::Color::parse(if light { "#d97706" } else { "#f59e0b" }).expect("colour")
}

/// The count badge's fill and text colours.
pub fn pending_badge(light: bool) -> (crate::theme::Color, crate::theme::Color) {
    let (fill, ink) = if light {
        ("#b45309", "#ffffff")
    } else {
        ("#f59e0b", "#1c1917")
    };
    (
        crate::theme::Color::parse(fill).expect("colour"),
        crate::theme::Color::parse(ink).expect("colour"),
    )
}

/// Points one pixel apart along a rounded rectangle of `width` x `height` with corner `radius`,
/// relative to its top-left corner, in clockwise order from the top-left end of the top edge.
pub fn rounded_outline(width: f32, height: f32, radius: f32, step: f32) -> Vec<(f32, f32)> {
    let radius = radius.clamp(0.0, width.min(height) / 2.0);
    let step = step.max(0.1);
    let mut points = Vec::new();
    let line = |from: (f32, f32), to: (f32, f32), points: &mut Vec<(f32, f32)>| {
        let length = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        let count = (length / step).ceil().max(1.0) as usize;
        for i in 0..count {
            let f = i as f32 / count as f32;
            points.push((from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f));
        }
    };
    let arc = |centre: (f32, f32), start: f32, points: &mut Vec<(f32, f32)>| {
        let length = radius * std::f32::consts::FRAC_PI_2;
        let count = (length / step).ceil().max(1.0) as usize;
        for i in 0..count {
            let a = (start + 90.0 * i as f32 / count as f32).to_radians();
            points.push((centre.0 + radius * a.cos(), centre.1 + radius * a.sin()));
        }
    };
    let (w, h, r) = (width, height, radius);
    line((r, 0.0), (w - r, 0.0), &mut points);
    arc((w - r, r), 270.0, &mut points);
    line((w, r), (w, h - r), &mut points);
    arc((w - r, h - r), 0.0, &mut points);
    line((w - r, h), (r, h), &mut points);
    arc((r, h - r), 90.0, &mut points);
    line((0.0, h - r), (0.0, r), &mut points);
    arc((r, r), 180.0, &mut points);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(healthy: bool, latency: Option<u128>) -> SessionHealth {
        SessionHealth {
            healthy,
            latency_ms: latency,
            read_only: false,
            environment: "development".into(),
            message: "boom".into(),
        }
    }

    #[test]
    fn labels_follow_the_react_rules() {
        assert_eq!(health_label(None, false), "Connecting…");
        assert_eq!(health_label(Some(&health(true, Some(12))), false), "12 ms");
        assert_eq!(
            health_label(Some(&health(true, None)), false),
            "Connecting…"
        );
        assert_eq!(health_label(Some(&health(false, None)), false), "Offline");
        assert_eq!(
            health_label(Some(&health(true, Some(12))), true),
            "Reconnecting…"
        );
    }

    #[test]
    fn colours_and_titles() {
        assert_eq!(health_color(None, false).hex(), "#f59e0b");
        assert_eq!(
            health_color(Some(&health(true, Some(1))), false).hex(),
            "#10b981"
        );
        assert_eq!(
            health_color(Some(&health(false, None)), false).hex(),
            "#ef4444"
        );
        assert_eq!(
            health_color(Some(&health(false, None)), true).hex(),
            "#f59e0b"
        );
        assert_eq!(
            health_title(Some(&health(false, None)), false),
            "Disconnected: boom"
        );
        assert_eq!(
            status_tooltip("production", "Prod DB", true, "5 ms"),
            "PRODUCTION • Prod DB • READ ONLY • 5 ms"
        );
        assert_eq!(environment_color("production").hex(), "#b91c1c");
    }

    #[test]
    fn the_sweep_turns_once_every_two_seconds() {
        use std::time::Duration;
        assert_eq!(sweep_rotation(Duration::ZERO), 0.0);
        assert!((sweep_rotation(Duration::from_millis(500)) - 90.0).abs() < 1e-3);
        assert!(sweep_rotation(Duration::from_millis(2_500)) - 90.0 < 1e-3);
    }

    #[test]
    fn the_comet_keeps_its_head_bright_and_thins_its_tail() {
        assert_eq!(comet_alpha(1.0), 1.0);
        assert_eq!(comet_alpha(0.0), 0.0);
        assert!(
            comet_alpha(0.5) < 0.3,
            "the tail falls off faster than linearly"
        );
        assert!(comet_alpha(0.9) > 0.8, "near the head it stays bright");
    }

    #[test]
    fn the_sweep_is_bright_just_behind_its_head_and_clear_ahead() {
        // Unturned: the head (full amber) sits just left of the top, the right half is clear.
        assert!(sweep_alpha(-0.01, -1.0, 0.0) > 0.99);
        assert_eq!(sweep_alpha(1.0, 0.0, 0.0), 0.0);
        assert_eq!(sweep_alpha(0.0, 1.0, 0.0), 0.0);
        assert!((sweep_alpha(-1.0, 0.0, 0.0) - 0.5).abs() < 1e-3);
        // A quarter turn moves the head to just above the right-hand side.
        assert!(sweep_alpha(1.0, -0.01, 90.0) > 0.99);
        // ...and the clear half to the bottom and left.
        assert_eq!(sweep_alpha(0.0, 1.0, 90.0), 0.0);
        assert!((sweep_alpha(-0.01, -1.0, 90.0) - 0.5).abs() < 0.01);
    }

    #[test]
    fn the_outline_follows_the_rounded_border() {
        let points = rounded_outline(100.0, 28.0, 5.0, 1.0);
        let perimeter = 2.0 * (90.0 + 18.0) + 2.0 * std::f32::consts::PI * 5.0;
        assert!((points.len() as f32 - perimeter).abs() < 8.0);
        assert!(points
            .iter()
            .all(|&(x, y)| (-0.01..=100.01).contains(&x) && (-0.01..=28.01).contains(&y)));
        assert_eq!(points[0], (5.0, 0.0));
    }
}
