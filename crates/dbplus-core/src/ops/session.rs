use crate::db::{AppState, NewSession};
use crate::ops::connection::{
    connect_pool, connection_by_id, credentials_for_connection, validate_connection_config_fields,
};
use serde::Serialize;

pub async fn close_session(state: &AppState, session_id: String) -> Result<(), String> {
    crate::db::SessionId::parse(&session_id)?;
    state.sessions.remove_session(&session_id);
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionHealth {
    pub healthy: bool,
    pub latency_ms: Option<u128>,
    pub read_only: bool,
    pub environment: String,
    pub message: String,
}

pub async fn check_session_health(
    state: &AppState,
    session_id: String,
) -> Result<SessionHealth, String> {
    let session = state
        .sessions
        .get_session(&session_id)
        .ok_or_else(|| "Session expired or invalid".to_string())?;

    if let Some(tunnel) = &session.tunnel {
        let mut child = tunnel.lock().await;
        if child
            .try_wait()
            .map_err(|_| "Failed to inspect the SSH tunnel".to_string())?
            .is_some()
        {
            return Ok(SessionHealth {
                healthy: false,
                latency_ms: None,
                read_only: session.read_only,
                environment: session.environment,
                message: "SSH tunnel disconnected".into(),
            });
        }
    }

    match session.pool.ping(5).await {
        Ok(latency_ms) => Ok(SessionHealth {
            healthy: true,
            latency_ms: Some(latency_ms),
            read_only: session.read_only,
            environment: session.environment,
            message: "Connected".into(),
        }),
        Err(message) => Ok(SessionHealth {
            healthy: false,
            latency_ms: None,
            read_only: session.read_only,
            environment: session.environment,
            message,
        }),
    }
}

/// Opens a session. `credential_handoff_key` names a manual-credential entry stored with
/// `AppState::store_manual_credentials` (the Tauri app used the window label for this).
pub async fn create_session(
    state: &AppState,
    credential_handoff_key: Option<&str>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;

    let (username, password) = if connection.credential_id.is_some() {
        credentials_for_connection(state, connection.credential_id.as_deref()).await?
    } else if let Some(manual) =
        credential_handoff_key.and_then(|key| state.take_manual_credentials(key))
    {
        (Some(manual.username), Some(manual.password))
    } else {
        (None, None)
    };

    let selected_database = database_name.or(connection.database_name.clone());
    let (pool, tunnel) = connect_pool(
        state,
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
        transaction_pooler: connection.db_type == "postgres"
            && crate::services::cloud_postgres::is_transaction_pooler(
                &connection.host,
                connection.port,
            ),
        environment: connection.environment,
    }))
}
