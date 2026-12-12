use crate::db::AppState;
use crate::models::Connection;
use dbplus_core::ops;
pub use dbplus_core::ops::connection::*;
use tauri::State;

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn diagnose_connection_config(
    state: State<'_, AppState>,
    diagnostic_id: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    tls_certificate_id: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
    ssh_auth_method: String,
    environment: String,
    read_only: bool,
    connect_timeout_seconds: i32,
    query_timeout_seconds: i32,
    query_row_limit: i32,
    query_result_limit_bytes: i32,
    idle_timeout_seconds: i32,
    ssh_timeout_seconds: i32,
    cloud_provider: Option<String>,
) -> Result<Vec<DiagnosticStage>, String> {
    ops::connection::diagnose_connection_config(
        &state,
        diagnostic_id,
        db_type,
        host,
        port,
        database_name,
        credential_id,
        ssl_mode,
        tls_certificate_id,
        ssh_enabled,
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        ssh_host_key_policy,
        ssh_auth_method,
        environment,
        read_only,
        connect_timeout_seconds,
        query_timeout_seconds,
        query_row_limit,
        query_result_limit_bytes,
        idle_timeout_seconds,
        ssh_timeout_seconds,
        cloud_provider,
    )
    .await
}

#[tauri::command]
pub fn cancel_connection_diagnostics(
    state: State<'_, AppState>,
    diagnostic_id: String,
) -> Result<bool, String> {
    ops::connection::cancel_connection_diagnostics(&state, diagnostic_id)
}

#[tauri::command]
pub async fn verify_connection_by_id(
    state: State<'_, AppState>,
    connection_id: i64,
) -> Result<(), String> {
    ops::connection::verify_connection_by_id(&state, connection_id).await
}

#[tauri::command]
pub async fn verify_connection_manual(
    state: State<'_, AppState>,
    connection_id: i64,
    username: String,
    password: String,
) -> Result<(), String> {
    ops::connection::verify_connection_manual(&state, connection_id, username, password).await
}

#[tauri::command]
pub async fn get_connection_string(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    ops::connection::get_connection_string(&state, connection_id, database_name).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn save_connection(
    state: State<'_, AppState>,
    name: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    tls_certificate_id: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
    ssh_auth_method: String,
    environment: String,
    read_only: bool,
    connect_timeout_seconds: i32,
    query_timeout_seconds: i32,
    query_row_limit: i32,
    query_result_limit_bytes: i32,
    idle_timeout_seconds: i32,
    ssh_timeout_seconds: i32,
    cloud_provider: Option<String>,
) -> Result<i64, String> {
    ops::connection::save_connection(
        &state,
        name,
        db_type,
        host,
        port,
        database_name,
        credential_id,
        ssl_mode,
        tls_certificate_id,
        ssh_enabled,
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        ssh_host_key_policy,
        ssh_auth_method,
        environment,
        read_only,
        connect_timeout_seconds,
        query_timeout_seconds,
        query_row_limit,
        query_result_limit_bytes,
        idle_timeout_seconds,
        ssh_timeout_seconds,
        cloud_provider,
    )
    .await
}

#[tauri::command]
pub async fn list_connections(state: State<'_, AppState>) -> Result<Vec<Connection>, String> {
    ops::connection::list_connections(&state).await
}

#[tauri::command]
pub async fn export_connection_profiles(
    state: State<'_, AppState>,
    connection_ids: Option<Vec<i64>>,
) -> Result<String, String> {
    ops::connection::export_connection_profiles(&state, connection_ids).await
}

#[tauri::command]
pub async fn import_connection_profiles(
    state: State<'_, AppState>,
    content: String,
    relink_vault_items: bool,
) -> Result<ConnectionProfileImportResult, String> {
    ops::connection::import_connection_profiles(&state, content, relink_vault_items).await
}

#[tauri::command]
pub async fn delete_connection(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    ops::connection::delete_connection(&state, id).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn update_connection(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    tls_certificate_id: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
    ssh_auth_method: String,
    environment: String,
    read_only: bool,
    connect_timeout_seconds: i32,
    query_timeout_seconds: i32,
    query_row_limit: i32,
    query_result_limit_bytes: i32,
    idle_timeout_seconds: i32,
    ssh_timeout_seconds: i32,
    cloud_provider: Option<String>,
) -> Result<(), String> {
    ops::connection::update_connection(
        &state,
        id,
        name,
        db_type,
        host,
        port,
        database_name,
        credential_id,
        ssl_mode,
        tls_certificate_id,
        ssh_enabled,
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        ssh_host_key_policy,
        ssh_auth_method,
        environment,
        read_only,
        connect_timeout_seconds,
        query_timeout_seconds,
        query_row_limit,
        query_result_limit_bytes,
        idle_timeout_seconds,
        ssh_timeout_seconds,
        cloud_provider,
    )
    .await
}
