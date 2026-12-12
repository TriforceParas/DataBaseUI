use crate::db::AppState;
use dbplus_core::ops;
pub use dbplus_core::ops::session::*;
use tauri::{command, State, WebviewWindow};

#[tauri::command]
pub async fn close_session(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    ops::session::close_session(&state, session_id).await
}

#[tauri::command]
pub async fn check_session_health(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionHealth, String> {
    ops::session::check_session_health(&state, session_id).await
}

#[command]
pub async fn create_session(
    state: State<'_, AppState>,
    window: WebviewWindow,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    ops::session::create_session(&state, Some(window.label()), connection_id, database_name).await
}
