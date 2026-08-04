use crate::db::AppState;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tauri::State;
use uuid::Uuid;

const MAX_EVENTS: i64 = 5_000;
const MAX_LIST_EVENTS: i64 = 1_000;

const LEVELS: &[&str] = &["info", "warn", "error"];
const EVENTS: &[&str] = &[
    "data.read",
    "query.execute",
    "data.change",
    "schema.change",
    "connection.operation",
    "application.error",
];
const COMPONENTS: &[&str] = &[
    "workspace",
    "query_editor",
    "data_grid",
    "schema_editor",
    "connection",
    "frontend",
];
const OUTCOMES: &[&str] = &["success", "error", "cancelled"];
const ERROR_CODES: &[&str] = &[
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

fn validate_event(event: &StructuredEventInput) -> Result<(), String> {
    Uuid::parse_str(&event.correlation_id)
        .map_err(|_| "Correlation ID must be a UUID".to_string())?;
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
        return Err("Structured event contains a value outside the logging allowlist".to_string());
    }
    Ok(())
}

pub(crate) async fn record_event_internal(
    pool: &sqlx::SqlitePool,
    event: StructuredEventInput,
) -> Result<AppEvent, String> {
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
    .map_err(|_| "Failed to store application event".to_string())?;

    sqlx::query("DELETE FROM app_events WHERE timestamp < datetime('now', '-7 days')")
        .execute(pool)
        .await
        .map_err(|_| "Failed to expire application events".to_string())?;
    sqlx::query(
        "DELETE FROM app_events WHERE id NOT IN
         (SELECT id FROM app_events ORDER BY timestamp DESC, rowid DESC LIMIT ?)",
    )
    .bind(MAX_EVENTS)
    .execute(pool)
    .await
    .map_err(|_| "Failed to enforce the application event retention limit".to_string())?;

    sqlx::query_as::<_, AppEvent>(
        "SELECT id, datetime(timestamp) AS timestamp, correlation_id, level, event,
                component, outcome, duration_ms, rows_affected, error_code
         FROM app_events WHERE id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(|_| "Failed to read stored application event".to_string())
}

#[tauri::command]
pub async fn record_app_event(
    state: State<'_, AppState>,
    event: StructuredEventInput,
) -> Result<AppEvent, String> {
    record_event_internal(&state.db, event).await
}

#[tauri::command]
pub async fn list_app_events(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<AppEvent>, String> {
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
    .map_err(|_| "Failed to list application events".to_string())
}

#[tauri::command]
pub async fn clear_app_events(state: State<'_, AppState>) -> Result<(), String> {
    sqlx::query("DELETE FROM app_events")
        .execute(&state.db)
        .await
        .map_err(|_| "Failed to delete application events".to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::StructuredEventInput;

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
}
