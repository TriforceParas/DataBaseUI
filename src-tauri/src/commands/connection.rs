use crate::commands::credential::{build_connection_string, get_password_from_keyring};
use crate::commands::ssh::tunnel_for_connection;
use crate::db::{AppState, PoolWrapper};
use crate::models::{Connection, Credential};
use sqlx::{AnyConnection, Connection as SqlxConnection};
use tauri::State;
use zeroize::Zeroizing;

fn validate_network_host(host: &str, field: &str) -> Result<(), String> {
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('-')
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']'))
    {
        return Err(format!("Invalid {field}"));
    }
    Ok(())
}

pub(crate) fn validate_connection_config_fields(connection: &Connection) -> Result<(), String> {
    if connection.name.trim().is_empty() || connection.name.len() > 128 {
        return Err("Connection name must be between 1 and 128 characters".to_string());
    }
    if !matches!(connection.db_type.as_str(), "mysql" | "postgres" | "sqlite") {
        return Err("Unsupported database type".to_string());
    }
    if !(1..=65535).contains(&connection.port) && connection.db_type != "sqlite" {
        return Err("Database port must be between 1 and 65535".to_string());
    }
    if connection.db_type == "sqlite" {
        if connection.host.trim().is_empty()
            || connection.host.len() > 4096
            || connection.host.chars().any(char::is_control)
        {
            return Err("Invalid SQLite database path".to_string());
        }
    } else {
        validate_network_host(&connection.host, "database host")?;
    }
    if connection
        .database_name
        .as_deref()
        .is_some_and(|name| name.len() > 256 || name.chars().any(char::is_control))
    {
        return Err("Invalid database name".to_string());
    }
    if connection.ssl_mode.as_deref().is_some_and(|mode| {
        mode.len() > 32
            || !mode
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    }) {
        return Err("Invalid SSL mode".to_string());
    }
    if connection.ssh_enabled {
        validate_network_host(
            connection.ssh_host.as_deref().unwrap_or_default(),
            "SSH host",
        )?;
        if !(1..=65535).contains(&connection.ssh_port.unwrap_or(22)) {
            return Err("SSH port must be between 1 and 65535".to_string());
        }
        if connection
            .ssh_username
            .as_deref()
            .unwrap_or_default()
            .is_empty()
            || connection
                .ssh_key_id
                .as_deref()
                .unwrap_or_default()
                .is_empty()
        {
            return Err("SSH username and vaulted key are required".to_string());
        }
        if !matches!(
            connection
                .ssh_host_key_policy
                .as_deref()
                .unwrap_or("strict"),
            "strict" | "accept-new" | ""
        ) {
            return Err("Unsupported SSH host-key policy".to_string());
        }
    }
    Ok(())
}

/// Test an unsaved connection, including its SSH tunnel configuration.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn verify_connection_config(
    state: State<'_, AppState>,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
) -> Result<(), String> {
    let (username, password) = if let Some(id) = credential_id {
        let credential: Credential = sqlx::query_as(
            "SELECT id, name, username, datetime(created_at) as created_at
             FROM credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| format!("Credential not found: {}", e))?;
        let password = get_password_from_keyring(&credential.id)?;
        (
            Some(Zeroizing::new(credential.username)),
            Some(Zeroizing::new(password)),
        )
    } else {
        (None, None)
    };

    let connection = Connection {
        id: 0,
        name: "Connection test".into(),
        db_type,
        host,
        port,
        database_name,
        credential_id: None,
        ssl_mode,
        ssh_enabled,
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        ssh_host_key_policy,
        created_at: String::new(),
    };
    validate_connection_config_fields(&connection)?;
    let (database_host, database_port, _tunnel) = tunnel_for_connection(&connection).await?;
    let url = Zeroizing::new(build_connection_string(
        &connection.db_type,
        &database_host,
        database_port,
        connection.database_name.as_deref(),
        username.as_ref().map(|value| value.as_str()),
        password.as_ref().map(|value| value.as_str()),
        connection.ssl_mode.as_deref(),
    )?);
    PoolWrapper::new(url.as_str()).await.map(|_| ())
}

/// Verify connection using stored connection metadata and credentials
#[tauri::command]
pub async fn verify_connection_by_id(
    state: State<'_, AppState>,
    connection_id: i64,
) -> Result<(), String> {
    let conn: Connection = sqlx::query_as(
        "SELECT id, name, db_type, host, port, database_name, credential_id, ssl_mode,
         ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy,
         datetime(created_at) as created_at FROM connections WHERE id = ?",
    )
    .bind(connection_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| format!("Connection not found: {}", e))?;
    validate_connection_config_fields(&conn)?;
    let (username, password) = if let Some(id) = &conn.credential_id {
        let credential: Credential = sqlx::query_as(
            "SELECT id, name, username, datetime(created_at) as created_at
             FROM credentials WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| format!("Credential not found: {}", e))?;
        (
            Some(Zeroizing::new(credential.username)),
            Some(Zeroizing::new(get_password_from_keyring(&credential.id)?)),
        )
    } else {
        (None, None)
    };
    let (database_host, database_port, _tunnel) = tunnel_for_connection(&conn).await?;
    let url = Zeroizing::new(build_connection_string(
        &conn.db_type,
        &database_host,
        database_port,
        conn.database_name.as_deref(),
        username.as_ref().map(|value| value.as_str()),
        password.as_ref().map(|value| value.as_str()),
        conn.ssl_mode.as_deref(),
    )?);
    PoolWrapper::new(url.as_str()).await.map(|_| ())
}

/// Verify connection using stored metadata but manual credentials
#[tauri::command]
pub async fn verify_connection_manual(
    state: State<'_, AppState>,
    connection_id: i64,
    username: String,
    password: String,
) -> Result<(), String> {
    let password = Zeroizing::new(password);
    // Fetch connection metadata
    let conn: Connection = sqlx::query_as::<_, Connection>(
        "SELECT id, name, db_type, host, port, database_name, credential_id, ssl_mode,
         ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy,
         datetime(created_at) as created_at FROM connections WHERE id = ?",
    )
    .bind(connection_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| format!("Connection not found: {}", e))?;
    validate_connection_config_fields(&conn)?;
    if username.trim().is_empty()
        || username.len() > 256
        || username.chars().any(char::is_control)
        || password.len() > 64 * 1024
    {
        return Err("Invalid manual credentials".to_string());
    }

    let (database_host, database_port, _tunnel) = tunnel_for_connection(&conn).await?;
    let connection_string = Zeroizing::new(build_connection_string(
        &conn.db_type,
        &database_host,
        database_port,
        conn.database_name.as_deref(),
        Some(&username),
        Some(password.as_str()),
        conn.ssl_mode.as_deref(),
    )?);

    <AnyConnection as SqlxConnection>::connect(connection_string.as_str())
        .await
        .map_err(|e| format!("Failed to connect: {}", e))
        .map(|_| ())
}

/// Build connection string from connection ID by fetching metadata and credentials
async fn get_connection_string_internal(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    // Fetch connection metadata
    let conn: Connection = sqlx::query_as::<_, Connection>(
        "SELECT id, name, db_type, host, port, database_name, credential_id, ssl_mode,
         ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy,
         datetime(created_at) as created_at FROM connections WHERE id = ?",
    )
    .bind(connection_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| format!("Connection not found: {}", e))?;
    validate_connection_config_fields(&conn)?;

    let selected_database = database_name.or(conn.database_name.clone());
    if let Some(existing) = state
        .sessions
        .find_session(connection_id, selected_database.as_deref())
    {
        return Ok(existing);
    }

    // If credential_id is set, fetch credentials
    let (username, password) = if let Some(cred_id) = &conn.credential_id {
        // Fetch credential from DB
        let cred: Credential = sqlx::query_as::<_, Credential>(
            "SELECT id, name, username, datetime(created_at) as created_at FROM credentials WHERE id = ?"
        )
        .bind(cred_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| format!("Credential not found: {}", e))?;

        // Get password from keyring
        let password = get_password_from_keyring(&cred.id)?;
        (
            Some(Zeroizing::new(cred.username)),
            Some(Zeroizing::new(password)),
        )
    } else {
        (None, None)
    };

    let (database_host, database_port, tunnel) = tunnel_for_connection(&conn).await?;
    let connection_string = Zeroizing::new(build_connection_string(
        &conn.db_type,
        &database_host,
        database_port,
        selected_database.as_deref(),
        username.as_ref().map(|value| value.as_str()),
        password.as_ref().map(|value| value.as_str()),
        conn.ssl_mode.as_deref(),
    )?);

    let pool = PoolWrapper::new(connection_string.as_str()).await?;
    Ok(state
        .sessions
        .create_session(connection_id, selected_database, pool, tunnel))
}

/// Tauri command: Get connection string by connection ID
#[tauri::command]
pub async fn get_connection_string(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<String, String> {
    get_connection_string_internal(&state, connection_id, database_name).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_connection(
    state: State<'_, AppState>,
    name: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
) -> Result<i64, String> {
    let candidate = Connection {
        id: 0,
        name: name.clone(),
        db_type: db_type.clone(),
        host: host.clone(),
        port,
        database_name: database_name.clone(),
        credential_id: credential_id.clone(),
        ssl_mode: ssl_mode.clone(),
        ssh_enabled,
        ssh_host: ssh_host.clone(),
        ssh_port,
        ssh_username: ssh_username.clone(),
        ssh_key_id: ssh_key_id.clone(),
        ssh_host_key_policy: ssh_host_key_policy.clone(),
        created_at: String::new(),
    };
    validate_connection_config_fields(&candidate)?;
    let result = sqlx::query(
        "INSERT INTO connections (
            name, db_type, host, port, database_name, credential_id, ssl_mode,
            ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&db_type)
    .bind(&host)
    .bind(port)
    .bind(&database_name)
    .bind(&credential_id)
    .bind(&ssl_mode)
    .bind(ssh_enabled)
    .bind(&ssh_host)
    .bind(ssh_port)
    .bind(&ssh_username)
    .bind(&ssh_key_id)
    .bind(&ssh_host_key_policy)
    .execute(&state.db)
    .await
    .map_err(|e| format!("Failed to save connection: {}", e))?;

    Ok(result.last_insert_rowid())
}

#[tauri::command]
pub async fn list_connections(state: State<'_, AppState>) -> Result<Vec<Connection>, String> {
    sqlx::query_as::<_, Connection>(
        "SELECT id, name, db_type, host, port, database_name, credential_id, ssl_mode,
         ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id, ssh_host_key_policy,
         datetime(created_at) as created_at FROM connections ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| format!("Failed to list connections: {}", e))
}

#[tauri::command]
pub async fn delete_connection(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    sqlx::query("DELETE FROM connections WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| format!("Failed to delete connection: {}", e))?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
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
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
) -> Result<(), String> {
    let candidate = Connection {
        id,
        name: name.clone(),
        db_type: db_type.clone(),
        host: host.clone(),
        port,
        database_name: database_name.clone(),
        credential_id: credential_id.clone(),
        ssl_mode: ssl_mode.clone(),
        ssh_enabled,
        ssh_host: ssh_host.clone(),
        ssh_port,
        ssh_username: ssh_username.clone(),
        ssh_key_id: ssh_key_id.clone(),
        ssh_host_key_policy: ssh_host_key_policy.clone(),
        created_at: String::new(),
    };
    validate_connection_config_fields(&candidate)?;
    sqlx::query(
        "UPDATE connections SET name = ?, db_type = ?, host = ?, port = ?,
         database_name = ?, credential_id = ?, ssl_mode = ?, ssh_enabled = ?,
         ssh_host = ?, ssh_port = ?, ssh_username = ?, ssh_key_id = ?,
         ssh_host_key_policy = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(&db_type)
    .bind(&host)
    .bind(port)
    .bind(&database_name)
    .bind(&credential_id)
    .bind(&ssl_mode)
    .bind(ssh_enabled)
    .bind(&ssh_host)
    .bind(ssh_port)
    .bind(&ssh_username)
    .bind(&ssh_key_id)
    .bind(&ssh_host_key_policy)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| format!("Failed to update connection: {}", e))?;
    Ok(())
}
