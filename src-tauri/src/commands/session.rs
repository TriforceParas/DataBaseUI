use crate::commands::credential::get_password_from_keyring;
use crate::commands::ssh::tunnel_for_connection;
use crate::db::{AppState, PoolWrapper};
use tauri::{command, State, WebviewWindow};
use zeroize::Zeroizing;

#[command]
pub async fn create_session(
    state: State<'_, AppState>,
    window: WebviewWindow,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    // Reuse existing logic to get credentials and build connection URL

    // 1. Fetch connection details
    let conn: crate::models::Connection = sqlx::query_as::<_, crate::models::Connection>(
        "SELECT id, name, db_type, host, port, database_name, credential_id, ssl_mode,
         ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy,
         datetime(created_at) as created_at FROM connections WHERE id = ?",
    )
    .bind(connection_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| format!("Connection not found: {}", e))?;
    crate::commands::connection::validate_connection_config_fields(&conn)?;

    // 2. Fetch credentials if needed
    let (username, password) = if let Some(cred_id) = &conn.credential_id {
        let cred: crate::models::Credential = sqlx::query_as::<_, crate::models::Credential>(
            "SELECT id, name, username, datetime(created_at) as created_at FROM credentials WHERE id = ?"
        )
        .bind(cred_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| format!("Credential not found: {}", e))?;

        let password = get_password_from_keyring(&cred.id)?;
        (
            Some(Zeroizing::new(cred.username)),
            Some(Zeroizing::new(password)),
        )
    } else if let Some(manual) = state.take_manual_credentials(window.label()) {
        (Some(manual.username), Some(manual.password))
    } else {
        (None, None)
    };

    // 3. Build connection string
    let (database_host, database_port, tunnel) = tunnel_for_connection(&conn).await?;
    let url = Zeroizing::new(crate::commands::credential::build_connection_string(
        &conn.db_type,
        &database_host,
        database_port,
        database_name.as_deref().or(conn.database_name.as_deref()),
        username.as_ref().map(|value| value.as_str()),
        password.as_ref().map(|value| value.as_str()),
        conn.ssl_mode.as_deref(),
    )?);

    // 4. Create Pool
    let pool = PoolWrapper::new(url.as_str()).await?;

    // 5. Store in SessionManager
    let session_id = state.sessions.create_session(
        connection_id,
        database_name.clone().or(conn.database_name),
        pool,
        tunnel,
    );

    Ok(session_id)
}

#[command]
pub async fn close_session(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    state.sessions.remove_session(&session_id);
    Ok(())
}
