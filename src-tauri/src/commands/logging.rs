use crate::db::AppState;
use dbplus_core::ops;
pub use dbplus_core::ops::logging::*;
use tauri::State;

#[tauri::command]
pub async fn record_app_event(
    state: State<'_, AppState>,
    event: StructuredEventInput,
) -> Result<AppEvent, String> {
    ops::logging::record_app_event(&state, event).await
}

#[tauri::command]
pub async fn list_app_events(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<AppEvent>, String> {
    ops::logging::list_app_events(&state, limit).await
}

#[tauri::command]
pub async fn clear_app_events(state: State<'_, AppState>) -> Result<(), String> {
    ops::logging::clear_app_events(&state).await
}
