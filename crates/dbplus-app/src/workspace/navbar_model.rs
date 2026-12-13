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
}
