use super::*;

pub const CONNECTION_SELECT: &str =
    "id, name, db_type, host, port, database_name, credential_id, ssl_mode,
     tls_certificate_id, ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id,
     ssh_host_key_policy, ssh_auth_method, environment, read_only,
     connect_timeout_seconds, query_timeout_seconds, query_row_limit,
     query_result_limit_bytes, idle_timeout_seconds,
     ssh_timeout_seconds, cloud_provider, datetime(last_opened_at) AS last_opened_at,
     datetime(created_at) AS created_at";

pub async fn connection_by_id(state: &AppState, connection_id: i64) -> CoreResult<Connection> {
    let sql = format!("SELECT {CONNECTION_SELECT} FROM connections WHERE id = ?");
    sqlx::query_as::<_, Connection>(crate::db::dynamic_sql(&sql))
        .bind(connection_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| CoreError::not_found("Connection not found"))
}

pub async fn credentials_for_connection(
    state: &AppState,
    credential_id: Option<&str>,
) -> CoreResult<(Option<Zeroizing<String>>, Option<Zeroizing<String>>)> {
    let Some(id) = credential_id else {
        return Ok((None, None));
    };
    let credential: Credential = sqlx::query_as(
        "SELECT id, name, username, datetime(created_at) AS created_at
         FROM credentials WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| CoreError::not_found("Credential metadata not found"))?;
    Ok((
        Some(Zeroizing::new(credential.username)),
        Some(Zeroizing::new(get_password_from_keyring(&credential.id)?)),
    ))
}

pub async fn insert_connection_record<'executor, Executor>(
    database: Executor,
    connection: &Connection,
) -> CoreResult<i64>
where
    Executor: sqlx::Executor<'executor, Database = sqlx::Sqlite>,
{
    let result = sqlx::query(
        "INSERT INTO connections (
            name, db_type, host, port, database_name, credential_id, ssl_mode,
            tls_certificate_id, ssh_enabled, ssh_host, ssh_port, ssh_username,
            ssh_key_id, ssh_host_key_policy, ssh_auth_method, environment, read_only,
            connect_timeout_seconds, query_timeout_seconds, query_row_limit,
            query_result_limit_bytes, idle_timeout_seconds,
            ssh_timeout_seconds, cloud_provider
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(connection.name.trim())
    .bind(&connection.db_type)
    .bind(&connection.host)
    .bind(connection.port)
    .bind(&connection.database_name)
    .bind(&connection.credential_id)
    .bind(&connection.ssl_mode)
    .bind(&connection.tls_certificate_id)
    .bind(connection.ssh_enabled)
    .bind(&connection.ssh_host)
    .bind(connection.ssh_port)
    .bind(&connection.ssh_username)
    .bind(&connection.ssh_key_id)
    .bind(&connection.ssh_host_key_policy)
    .bind(&connection.ssh_auth_method)
    .bind(&connection.environment)
    .bind(connection.read_only)
    .bind(connection.connect_timeout_seconds)
    .bind(connection.query_timeout_seconds)
    .bind(connection.query_row_limit)
    .bind(connection.query_result_limit_bytes)
    .bind(connection.idle_timeout_seconds)
    .bind(connection.ssh_timeout_seconds)
    .bind(&connection.cloud_provider)
    .execute(database)
    .await
    .map_err(|_| CoreError::other("Failed to save imported connection profile"))?;
    Ok(result.last_insert_rowid())
}

pub async fn vault_item_name(
    database: &sqlx::SqlitePool,
    table: &str,
    id: Option<&str>,
) -> Option<String> {
    let id = id?;
    let query = format!("SELECT name FROM {table} WHERE id = ?");
    sqlx::query_scalar(crate::db::dynamic_sql(&query))
        .bind(id)
        .fetch_optional(database)
        .await
        .ok()
        .flatten()
}

pub async fn vault_item_id(
    database: &sqlx::SqlitePool,
    table: &str,
    name: Option<&str>,
) -> Option<String> {
    let name = name?;
    let query = format!("SELECT id FROM {table} WHERE name = ? ORDER BY created_at DESC LIMIT 1");
    sqlx::query_scalar(crate::db::dynamic_sql(&query))
        .bind(name)
        .fetch_optional(database)
        .await
        .ok()
        .flatten()
}

#[allow(clippy::too_many_arguments)]
pub async fn save_connection(
    state: &AppState,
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
) -> CoreResult<i64> {
    let mut candidate = connection_candidate(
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
    );
    candidate.name = name;
    validate_connection_config_fields(&candidate)?;
    insert_connection_record(&state.db, &candidate)
        .await
        .map_err(|_| CoreError::other("Failed to save connection"))
}

pub async fn list_connections(state: &AppState) -> CoreResult<Vec<Connection>> {
    let sql = format!("SELECT {CONNECTION_SELECT} FROM connections ORDER BY created_at DESC");
    sqlx::query_as::<_, Connection>(crate::db::dynamic_sql(&sql))
        .fetch_all(&state.db)
        .await
        .map_err(|error| CoreError::from(error).context("Failed to list connections"))
}

pub async fn delete_connection(state: &AppState, id: i64) -> CoreResult<()> {
    if id <= 0 {
        return Err(CoreError::invalid("Invalid connection ID"));
    }
    sqlx::query("DELETE FROM connections WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|error| CoreError::from(error).context("Failed to delete connection"))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn update_connection(
    state: &AppState,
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
) -> CoreResult<()> {
    let mut candidate = connection_candidate(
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
    );
    candidate.id = id;
    candidate.name = name;
    validate_connection_config_fields(&candidate)?;

    let result = sqlx::query(
        "UPDATE connections SET name = ?, db_type = ?, host = ?, port = ?,
         database_name = ?, credential_id = ?, ssl_mode = ?, tls_certificate_id = ?,
         ssh_enabled = ?, ssh_host = ?, ssh_port = ?, ssh_username = ?, ssh_key_id = ?,
         ssh_host_key_policy = ?, ssh_auth_method = ?, environment = ?, read_only = ?,
         connect_timeout_seconds = ?, query_timeout_seconds = ?, query_row_limit = ?,
         query_result_limit_bytes = ?, idle_timeout_seconds = ?,
         ssh_timeout_seconds = ?, cloud_provider = ? WHERE id = ?",
    )
    .bind(candidate.name.trim())
    .bind(&candidate.db_type)
    .bind(&candidate.host)
    .bind(candidate.port)
    .bind(&candidate.database_name)
    .bind(&candidate.credential_id)
    .bind(&candidate.ssl_mode)
    .bind(&candidate.tls_certificate_id)
    .bind(candidate.ssh_enabled)
    .bind(&candidate.ssh_host)
    .bind(candidate.ssh_port)
    .bind(&candidate.ssh_username)
    .bind(&candidate.ssh_key_id)
    .bind(&candidate.ssh_host_key_policy)
    .bind(&candidate.ssh_auth_method)
    .bind(&candidate.environment)
    .bind(candidate.read_only)
    .bind(candidate.connect_timeout_seconds)
    .bind(candidate.query_timeout_seconds)
    .bind(candidate.query_row_limit)
    .bind(candidate.query_result_limit_bytes)
    .bind(candidate.idle_timeout_seconds)
    .bind(candidate.ssh_timeout_seconds)
    .bind(&candidate.cloud_provider)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|error| CoreError::from(error).context("Failed to update connection"))?;
    if result.rows_affected() == 0 {
        return Err(CoreError::not_found("Connection not found"));
    }
    Ok(())
}
