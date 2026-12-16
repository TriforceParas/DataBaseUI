use crate::db::AppState;
use crate::CoreError;
use crate::CoreResult;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

pub const MAX_EVENTS: i64 = 5_000;

pub const MAX_LIST_EVENTS: i64 = 1_000;

pub const LEVELS: &[&str] = &["info", "warn", "error"];

pub const EVENTS: &[&str] = &[
    "data.read",
    "query.execute",
    "data.change",
    "schema.change",
    "connection.operation",
    "application.error",
];

pub const COMPONENTS: &[&str] = &[
    "workspace",
    "query_editor",
    "data_grid",
    "schema_editor",
    "connection",
    "frontend",
];

pub const OUTCOMES: &[&str] = &["success", "error", "cancelled"];

pub const ERROR_CODES: &[&str] = &[
    "none",
    "cancelled",
    "timeout",
    "constraint",
    "authorization",
    "connection",
    "unknown",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredEventInput {
    pub correlation_id: String,
    pub level: String,
    pub event: String,
    pub component: String,
    pub outcome: String,
    pub duration_ms: Option<i64>,
    pub rows_affected: Option<i64>,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AppEvent {
    pub id: String,
    pub timestamp: String,
    pub correlation_id: String,
    pub level: String,
    pub event: String,
    pub component: String,
    pub outcome: String,
    pub duration_ms: Option<i64>,
    pub rows_affected: Option<i64>,
    pub error_code: Option<String>,
}

pub fn validate_event(event: &StructuredEventInput) -> CoreResult<()> {
    Uuid::parse_str(&event.correlation_id)
        .map_err(|_| CoreError::invalid("Correlation ID must be a UUID"))?;
    if !LEVELS.contains(&event.level.as_str())
        || !EVENTS.contains(&event.event.as_str())
        || !COMPONENTS.contains(&event.component.as_str())
        || !OUTCOMES.contains(&event.outcome.as_str())
        || event
            .error_code
            .as_deref()
            .is_some_and(|code| !ERROR_CODES.contains(&code))
        || event
            .duration_ms
            .is_some_and(|value| !(0..=86_400_000).contains(&value))
        || event.rows_affected.is_some_and(|value| value < 0)
    {
        return Err(CoreError::invalid(
            "Structured event contains a value outside the logging allowlist",
        ));
    }
    Ok(())
}

pub async fn record_event_internal(
    pool: &sqlx::SqlitePool,
    event: StructuredEventInput,
) -> CoreResult<AppEvent> {
    validate_event(&event)?;
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO app_events
         (id, correlation_id, level, event, component, outcome, duration_ms, rows_affected, error_code)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&event.correlation_id)
    .bind(&event.level)
    .bind(&event.event)
    .bind(&event.component)
    .bind(&event.outcome)
    .bind(event.duration_ms)
    .bind(event.rows_affected)
    .bind(&event.error_code)
    .execute(pool)
    .await
    .map_err(|_| CoreError::other("Failed to store application event"))?;

    sqlx::query("DELETE FROM app_events WHERE timestamp < datetime('now', '-7 days')")
        .execute(pool)
        .await
        .map_err(|_| CoreError::other("Failed to expire application events"))?;
    sqlx::query(
        "DELETE FROM app_events WHERE id NOT IN
         (SELECT id FROM app_events ORDER BY timestamp DESC, rowid DESC LIMIT ?)",
    )
    .bind(MAX_EVENTS)
    .execute(pool)
    .await
    .map_err(|_| CoreError::other("Failed to enforce the application event retention limit"))?;

    sqlx::query_as::<_, AppEvent>(
        "SELECT id, datetime(timestamp) AS timestamp, correlation_id, level, event,
                component, outcome, duration_ms, rows_affected, error_code
         FROM app_events WHERE id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(|_| CoreError::other("Failed to read stored application event"))
}

/// Error class stored for a failure; the raw message never reaches the log (`classifyError`).
pub fn classify_error(raw: Option<&str>) -> &'static str {
    let value = raw.unwrap_or("").to_lowercase();
    if value.is_empty() {
        "none"
    } else if value.contains("cancel") {
        "cancelled"
    } else if value.contains("timeout") || value.contains("timed out") {
        "timeout"
    } else if value.contains("constraint")
        || value.contains("foreign key")
        || value.contains("unique")
    {
        "constraint"
    } else if value.contains("permission")
        || value.contains("denied")
        || value.contains("read-only")
    {
        "authorization"
    } else if value.contains("connect") || value.contains("session") || value.contains("network") {
        "connection"
    } else {
        "unknown"
    }
}

/// Event and component for a statement, from its first keyword only (`classifyOperation`).
pub fn classify_operation(statement: &str, has_table: bool) -> (&'static str, &'static str) {
    let keyword = statement
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_uppercase();
    let grid_or_editor = if has_table {
        "data_grid"
    } else {
        "query_editor"
    };
    match keyword.as_str() {
        "SELECT" | "SHOW" | "PRAGMA" | "EXPLAIN" | "DESCRIBE" => ("data.read", grid_or_editor),
        "CREATE" | "ALTER" | "DROP" | "TRUNCATE" | "RENAME" => ("schema.change", "schema_editor"),
        "INSERT" | "UPDATE" | "DELETE" | "SET" | "BATCH" => ("data.change", grid_or_editor),
        _ => ("query.execute", "query_editor"),
    }
}

/// The redacted event for one run: no SQL, identifiers, values or error text.
pub fn event_for_run(
    statement: &str,
    ok: bool,
    has_table: bool,
    error: Option<&str>,
    rows: Option<usize>,
) -> StructuredEventInput {
    let (event, component) = classify_operation(statement, has_table);
    let code = classify_error(error);
    StructuredEventInput {
        correlation_id: Uuid::new_v4().to_string(),
        level: if ok { "info" } else { "error" }.into(),
        event: event.into(),
        component: component.into(),
        outcome: if ok {
            "success"
        } else if code == "cancelled" {
            "cancelled"
        } else {
            "error"
        }
        .into(),
        duration_ms: None,
        rows_affected: rows.map(|r| r as i64),
        error_code: Some(code.into()),
    }
}

pub async fn record_app_event(
    state: &AppState,
    event: StructuredEventInput,
) -> CoreResult<AppEvent> {
    record_event_internal(&state.db, event).await
}

pub async fn list_app_events(state: &AppState, limit: Option<i64>) -> CoreResult<Vec<AppEvent>> {
    let limit = limit.unwrap_or(500).clamp(1, MAX_LIST_EVENTS);
    sqlx::query_as::<_, AppEvent>(
        "SELECT id, datetime(timestamp) AS timestamp, correlation_id, level, event,
                component, outcome, duration_ms, rows_affected, error_code
         FROM app_events
         WHERE timestamp >= datetime('now', '-7 days')
         ORDER BY timestamp DESC, rowid DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&state.db)
    .await
    .map_err(|_| CoreError::other("Failed to list application events"))
}

pub async fn clear_app_events(state: &AppState) -> CoreResult<()> {
    sqlx::query("DELETE FROM app_events")
        .execute(&state.db)
        .await
        .map_err(|_| CoreError::other("Failed to delete application events"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        classify_error, classify_operation, event_for_run, validate_event, StructuredEventInput,
    };

    #[test]
    fn rejects_sql_and_secret_shaped_unknown_fields() {
        let payload = r#"{
            "correlation_id":"1e73612d-d40a-47e9-916b-b200a0132088",
            "level":"info","event":"query.execute","component":"query_editor",
            "outcome":"success","sql":"SELECT password FROM users","secret":"token"
        }"#;
        assert!(serde_json::from_str::<StructuredEventInput>(payload).is_err());
    }

    #[test]
    fn accepts_only_bounded_allowlisted_metadata() {
        let payload = r#"{
            "correlation_id":"1e73612d-d40a-47e9-916b-b200a0132088",
            "level":"info","event":"query.execute","component":"query_editor",
            "outcome":"success","duration_ms":15,"rows_affected":2,"error_code":"none"
        }"#;
        let event = serde_json::from_str::<StructuredEventInput>(payload).unwrap();
        assert_eq!(event.event, "query.execute");
    }

    #[test]
    fn runs_are_classified_without_keeping_sql_or_error_text() {
        let event = event_for_run("  select * from secrets", true, false, None, Some(3));
        assert_eq!(
            (event.event.as_str(), event.component.as_str()),
            ("data.read", "query_editor")
        );
        assert_eq!(event.rows_affected, Some(3));
        validate_event(&event).expect("within the allowlist");

        let failed = event_for_run(
            "DROP TABLE x",
            false,
            false,
            Some("Query failed: permission denied for table x"),
            None,
        );
        assert_eq!(failed.event, "schema.change");
        assert_eq!(failed.outcome, "error");
        assert_eq!(failed.error_code.as_deref(), Some("authorization"));
        validate_event(&failed).expect("within the allowlist");

        let cancelled = event_for_run(
            "update t set a=1",
            false,
            true,
            Some("cancelled by user"),
            None,
        );
        assert_eq!(
            (cancelled.component.as_str(), cancelled.outcome.as_str()),
            ("data_grid", "cancelled")
        );
        assert_eq!(
            classify_error(Some("Query timed out after 30 seconds")),
            "timeout"
        );
        assert_eq!(
            classify_operation("vacuum", false),
            ("query.execute", "query_editor")
        );
    }
}
