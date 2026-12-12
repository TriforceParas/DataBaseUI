use crate::commands::connection::{
    connect_pool, connection_by_id, credentials_for_connection, validate_connection_config_fields,
};
use crate::db::{AppState, NewSession};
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
    let connection = connection_by_id(&state, connection_id).await?;
    validate_connection_config_fields(&connection)?;

    let (username, password) = if connection.credential_id.is_some() {
        credentials_for_connection(&state, connection.credential_id.as_deref()).await?
    } else if let Some(manual) = state.take_manual_credentials(window.label()) {
        (Some(manual.username), Some(manual.password))
    } else {
        (None, None)
    };

    let selected_database = database_name.or(connection.database_name.clone());
    let (pool, tunnel) = connect_pool(
        &state,
        &connection,
        selected_database.as_deref(),
        username.as_ref(),
        password.as_ref(),
    )
    .await?;

    // Drives "Continue" on the welcome screen. Best effort: a failed stamp must not block
    // a connection that just succeeded.
    if let Err(error) =
        sqlx::query("UPDATE connections SET last_opened_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(connection_id)
            .execute(&state.db)
            .await
    {
        log::warn!("Could not record last_opened_at for connection {connection_id}: {error}");
    }

    Ok(state.sessions.create_session(NewSession {
        connection_id,
        database_name: selected_database,
        pool,
        tunnel,
        read_only: connection.read_only,
        query_timeout_seconds: connection.query_timeout_seconds as u64,
        query_row_limit: connection.query_row_limit as usize,
        query_result_limit_bytes: connection.query_result_limit_bytes as usize,
        environment: connection.environment,
    }))
}
