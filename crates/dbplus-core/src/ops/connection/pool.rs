use super::*;

pub async fn connect_pool(
    state: &AppState,
    connection: &Connection,
    selected_database: Option<&str>,
    username: Option<&Zeroizing<String>>,
    password: Option<&Zeroizing<String>>,
) -> CoreResult<(PoolWrapper, Option<Arc<Mutex<Child>>>)> {
    let engine = Engine::parse(&connection.db_type)?;
    let tls = get_tls_material(state, connection.tls_certificate_id.as_deref()).await?;
    let (database_host, database_port, tunnel) = tunnel_for_connection(connection).await?;
    let url = if matches!(engine, Engine::Mssql | Engine::Oracle) {
        None
    } else {
        Some(Zeroizing::new(build_connection_string(
            engine,
            &database_host,
            database_port,
            selected_database,
            username.map(|value| value.as_str()),
            password.map(|value| value.as_str()),
            connection.ssl_mode.as_deref(),
        )?))
    };

    let mut last_error = CoreError::new(ErrorKind::Connection, "Database connection failed");
    for attempt in 0..3 {
        match PoolWrapper::new(
            url.as_ref().map(|value| value.as_str()),
            engine,
            &database_host,
            database_port,
            selected_database,
            username.map(|value| value.as_str()),
            password.map(|value| value.as_str()),
            connection.ssl_mode.as_deref(),
            &tls,
            connection.connect_timeout_seconds as u64,
            connection.idle_timeout_seconds as u64,
            connection.read_only,
            // Detect from the profile's real endpoint; through an SSH tunnel the pool sees
            // 127.0.0.1.
            engine == Engine::Postgres
                && cloud_postgres::is_transaction_pooler(&connection.host, connection.port),
        )
        .await
        {
            Ok(pool) => return Ok((pool, tunnel)),
            Err(error) if !crate::db::worth_retrying(&error) => return Err(error),
            Err(error) => last_error = error,
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(250 * (1_u64 << attempt))).await;
        }
    }
    Err(last_error)
}

#[allow(clippy::too_many_arguments)]
pub fn connection_candidate(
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
) -> Connection {
    Connection {
        id: 0,
        name: "Connection test".into(),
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
        last_opened_at: None,
        created_at: String::new(),
    }
}

pub async fn open_session_internal(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<SessionId> {
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;
    let selected_database = database_name.or(connection.database_name.clone());
    if let Some(existing) = state
        .sessions
        .find_session(connection_id, selected_database.as_deref())
    {
        return Ok(existing);
    }

    let (username, password) =
        credentials_for_connection(state, connection.credential_id.as_deref()).await?;
    let (pool, tunnel) = connect_pool(
        state,
        &connection,
        selected_database.as_deref(),
        username.as_ref(),
        password.as_ref(),
    )
    .await?;

    Ok(state.sessions.create_session(NewSession {
        connection_id,
        database_name: selected_database,
        pool,
        tunnel,
        read_only: connection.read_only,
        query_timeout_seconds: connection.query_timeout_seconds as u64,
        query_row_limit: connection.query_row_limit as usize,
        query_result_limit_bytes: connection.query_result_limit_bytes as usize,
        transaction_pooler: connection.engine() == Engine::Postgres
            && crate::services::cloud_postgres::is_transaction_pooler(
                &connection.host,
                connection.port,
            ),
        environment: connection.environment,
    }))
}

pub async fn open_session(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<SessionId> {
    open_session_internal(state, connection_id, database_name).await
}
