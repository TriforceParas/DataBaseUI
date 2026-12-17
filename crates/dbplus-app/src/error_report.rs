//! Unexpected-error reporting (the GPUI side of "frontend error reporting → app events").
//!
//! A panic is recorded as a fixed `application.error` event; the panic message and location go to
//! the local debug log only, never into the database, because a message can contain query text or
//! row data.

use std::panic::PanicHookInfo;

use dbplus_core::ops::logging::{record_event_internal, StructuredEventInput};
use uuid::Uuid;

use crate::backend::BackendHandle;

/// The event stored when the app hits an unexpected error.
pub fn application_error_event() -> StructuredEventInput {
    StructuredEventInput {
        correlation_id: Uuid::new_v4().to_string(),
        level: "error".into(),
        event: "application.error".into(),
        component: "frontend".into(),
        outcome: "error".into(),
        duration_ms: None,
        rows_affected: None,
        error_code: Some("unknown".into()),
    }
}

/// Records an unexpected error without waiting for the result.
pub fn report_unexpected_error(backend: &BackendHandle) {
    let pool = backend.state().db.clone();
    backend.spawn_detached(async move {
        if let Err(error) = record_event_internal(&pool, application_error_event()).await {
            log::warn!("Could not record the error event: {error}");
        }
    });
}

fn describe(info: &PanicHookInfo<'_>) -> String {
    let location = info.location().map_or_else(
        || "unknown location".to_string(),
        |l| format!("{}:{}", l.file(), l.line()),
    );
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-text panic payload".to_string());
    format!("panic at {location}: {message}")
}

/// Records every panic as an app event, then runs the previous hook (default stderr output).
pub fn install_panic_hook(backend: BackendHandle) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{}", describe(info));
        report_unexpected_error(&backend);
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::application_error_event;
    use dbplus_core::ops::logging::validate_event;

    #[test]
    fn the_event_passes_the_logging_allowlist() {
        assert!(validate_event(&application_error_event()).is_ok());
    }

    #[test]
    fn each_event_gets_its_own_correlation_id() {
        assert_ne!(
            application_error_event().correlation_id,
            application_error_event().correlation_id
        );
    }

    #[test]
    fn the_event_carries_no_free_text() {
        let event = application_error_event();
        assert_eq!(
            (
                event.level.as_str(),
                event.event.as_str(),
                event.component.as_str(),
                event.outcome.as_str()
            ),
            ("error", "application.error", "frontend", "error")
        );
        assert_eq!(event.error_code.as_deref(), Some("unknown"));
    }
}
