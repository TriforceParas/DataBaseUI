use crate::db::{AppState, NewSession, PoolWrapper};
use crate::features::engines::Engine;
use crate::models::{Connection, Credential};
use crate::ops::credential::{build_connection_string, get_password_from_keyring};
use crate::ops::ssh::tunnel_for_connection;
use crate::ops::tls::get_tls_material;
use crate::services::cloud_postgres;
use crate::{CoreError, CoreResult, ErrorKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::Child;
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const CONNECTION_SELECT: &str =
    "id, name, db_type, host, port, database_name, credential_id, ssl_mode,
     tls_certificate_id, ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_key_id,
     ssh_host_key_policy, ssh_auth_method, environment, read_only,
     connect_timeout_seconds, query_timeout_seconds, query_row_limit,
     query_result_limit_bytes, idle_timeout_seconds,
     ssh_timeout_seconds, cloud_provider, datetime(last_opened_at) AS last_opened_at,
     datetime(created_at) AS created_at";

pub const CONNECTION_PROFILE_BUNDLE_VERSION: u32 = 1;

pub const MAX_CONNECTION_PROFILE_IMPORT_BYTES: usize = 1024 * 1024;

pub const MAX_CONNECTION_PROFILE_COUNT: usize = 1_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultLinkHints {
    credential_name: Option<String>,
    tls_certificate_name: Option<String>,
    ssh_key_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SanitizedConnectionProfile {
    name: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    ssl_mode: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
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
    vault_link_hints: VaultLinkHints,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionProfileBundle {
    format: String,
    version: u32,
    profiles: Vec<SanitizedConnectionProfile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionProfileImportResult {
    pub imported: usize,
    pub relinked_credentials: usize,
    pub relinked_tls_profiles: usize,
    pub relinked_ssh_keys: usize,
    pub needs_secret_relink: usize,
}

pub fn validate_network_host(host: &str, field: &str) -> CoreResult<()> {
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('-')
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']'))
    {
        return Err(CoreError::invalid(format!("Invalid {field}")));
    }
    Ok(())
}

pub fn validate_ssl_mode(engine: Engine, ssl_mode: Option<&str>) -> CoreResult<()> {
    let mode = ssl_mode.unwrap_or_default();
    if mode.is_empty() {
        return Ok(());
    }
    let allowed = match engine {
        Engine::Postgres => matches!(
            mode,
            "disable" | "allow" | "prefer" | "require" | "verify-ca" | "verify-full"
        ),
        Engine::Mysql => matches!(
            mode,
            "disabled" | "preferred" | "required" | "verify_ca" | "verify_identity"
        ),
        Engine::Mssql => matches!(mode, "required" | "trust-server-certificate"),
        Engine::Oracle => matches!(mode, "required" | "disabled"),
        Engine::Sqlite => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(CoreError::invalid(
            "Unsupported TLS mode for the selected database engine",
        ))
    }
}

pub fn validate_connection_config_fields(connection: &Connection) -> CoreResult<()> {
    if connection.name.trim().is_empty() || connection.name.len() > 128 {
        return Err(CoreError::invalid(
            "Connection name must be between 1 and 128 characters",
        ));
    }
    if !matches!(
        connection.db_type.as_str(),
        "mysql" | "postgres" | "sqlite" | "mssql" | "oracle"
    ) {
        return Err(CoreError::not_supported("Unsupported database type"));
    }
    if !(1..=65535).contains(&connection.port) && connection.engine() != Engine::Sqlite {
        return Err(CoreError::invalid(
            "Database port must be between 1 and 65535",
        ));
    }
    if connection.engine() == Engine::Postgres
        && connection.read_only
        && cloud_postgres::is_transaction_pooler(&connection.host, connection.port)
    {
        return Err(CoreError::other(
            cloud_postgres::TRANSACTION_POOLER_READ_ONLY_ERROR.to_string(),
        ));
    }
    if connection.engine() == Engine::Sqlite {
        if connection.host.trim().is_empty()
            || connection.host.len() > 4096
            || connection.host.chars().any(char::is_control)
        {
            return Err(CoreError::invalid("Invalid SQLite database path"));
        }
    } else {
        validate_network_host(&connection.host, "database host")?;
    }
    if connection
        .database_name
        .as_deref()
        .is_some_and(|name| name.len() > 256 || name.chars().any(char::is_control))
    {
        return Err(CoreError::invalid("Invalid database name"));
    }
    if connection.engine() == Engine::Oracle
        && connection
            .database_name
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
    {
        return Err(CoreError::invalid("Oracle service name is required"));
    }
    validate_ssl_mode(
        Engine::parse(&connection.db_type)?,
        connection.ssl_mode.as_deref(),
    )?;

    if let Some(id) = &connection.credential_id {
        Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid credential ID"))?;
    }
    if let Some(id) = &connection.tls_certificate_id {
        Uuid::parse_str(id)
            .map_err(|_| CoreError::invalid("Invalid TLS certificate profile ID"))?;
        if matches!(
            connection.engine(),
            Engine::Sqlite | Engine::Mssql | Engine::Oracle
        ) {
            return Err(CoreError::other(format!(
                "{} connections do not use DB+ PEM certificate profiles",
                connection.db_type
            )));
        }
    }

    if !matches!(
        connection.environment.as_str(),
        "development" | "test" | "staging" | "production"
    ) {
        return Err(CoreError::invalid("Unsupported environment label"));
    }
    if !(3..=120).contains(&connection.connect_timeout_seconds)
        || !(1..=3600).contains(&connection.query_timeout_seconds)
        || !(100..=100_000).contains(&connection.query_row_limit)
        || !(1024 * 1024..=100 * 1024 * 1024).contains(&connection.query_result_limit_bytes)
        || !(30..=86_400).contains(&connection.idle_timeout_seconds)
        || !(3..=120).contains(&connection.ssh_timeout_seconds)
    {
        return Err(
            CoreError::other("Connection budgets are out of range (connect/SSH 3-120s, query 1-3600s, rows 100-100000, result size 1-100 MiB, idle 30-86400s)"
                .to_string()),
        );
    }

    if let Some(provider) = connection.cloud_provider.as_deref() {
        if !matches!(
            provider,
            "aws-rds"
                | "cloud-sql"
                | "azure"
                | "neon"
                | "supabase"
                | "planetscale"
                | "oracle-cloud"
        ) {
            return Err(CoreError::invalid("Unsupported cloud preset"));
        }
        let verifies_identity = matches!(
            (connection.db_type.as_str(), connection.ssl_mode.as_deref()),
            ("postgres", Some("verify-full"))
                | ("mysql", Some("verify_identity"))
                | ("mssql", Some("required"))
                | ("oracle", Some("required"))
        );
        if !verifies_identity {
            return Err(CoreError::other(
                "Cloud presets require TLS certificate and hostname verification",
            ));
        }
    }

    if connection.ssh_enabled {
        validate_network_host(
            connection.ssh_host.as_deref().unwrap_or_default(),
            "SSH host",
        )?;
        if !(1..=65535).contains(&connection.ssh_port.unwrap_or(22)) {
            return Err(CoreError::invalid("SSH port must be between 1 and 65535"));
        }
        if connection
            .ssh_username
            .as_deref()
            .unwrap_or_default()
            .is_empty()
        {
            return Err(CoreError::invalid("SSH username is required"));
        }
        if !matches!(connection.ssh_auth_method.as_str(), "key" | "agent") {
            return Err(CoreError::invalid("Unsupported SSH authentication method"));
        }
        if connection.ssh_auth_method == "key" {
            let key_id = connection
                .ssh_key_id
                .as_deref()
                .ok_or_else(|| CoreError::invalid("A vaulted SSH key is required"))?;
            Uuid::parse_str(key_id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
        }
        if !matches!(
            connection
                .ssh_host_key_policy
                .as_deref()
                .unwrap_or("strict"),
            "strict" | "accept-new" | ""
        ) {
            return Err(CoreError::invalid("Unsupported SSH host-key policy"));
        }
    }
    Ok(())
}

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

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticStage {
    pub stage: String,
    pub status: String,
    pub message: String,
    pub recovery: String,
    pub duration_ms: u128,
}

pub fn diagnostic(stage: &str, status: &str, message: &str, started: Instant) -> DiagnosticStage {
    DiagnosticStage {
        stage: stage.to_string(),
        status: status.to_string(),
        message: message.to_string(),
        recovery: match (stage, status) {
            (_, "passed") => String::new(),
            ("Configuration", _) => "Review required fields and the displayed safety ranges.".into(),
            ("DNS", _) => "Check the host name, VPN, DNS resolver, and SSH endpoint.".into(),
            ("TCP", _) => "Check the port, firewall, VPN, security group, and database listener.".into(),
            ("SSH authentication", _) => "Confirm the SSH agent or vaulted key, passphrase, username, and host-key policy.".into(),
            ("Port forwarding", _) => "Confirm the database host and port are reachable from the SSH host.".into(),
            ("TLS negotiation", _) => "Confirm the TLS mode, CA trust, client certificate, and server name.".into(),
            ("Database authentication", _) => "Confirm the vaulted credential, TLS profile, database name, and server access policy.".into(),
            _ => "Review the connection profile and retry the diagnostic.".into(),
        },
        duration_ms: started.elapsed().as_millis(),
    }
}

pub async fn wait_for_cancellation(cancelled: Arc<AtomicBool>) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub fn cancelled_stage() -> DiagnosticStage {
    DiagnosticStage {
        stage: "Cancelled".into(),
        status: "cancelled".into(),
        message: "Connection diagnostics were cancelled; no write operation was performed.".into(),
        recovery: "Adjust the connection profile and run diagnostics again when ready.".into(),
        duration_ms: 0,
    }
}

pub struct OperationGuard<'a> {
    state: &'a AppState,
    id: String,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.state.finish_operation(&self.id);
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn diagnose_connection_config(
    state: &AppState,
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
) -> CoreResult<Vec<DiagnosticStage>> {
    let cancelled = state.start_cancellable_operation(&diagnostic_id)?;
    let _guard = OperationGuard {
        state,
        id: diagnostic_id,
    };
    let connection = connection_candidate(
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

    let mut stages = Vec::new();
    let started = Instant::now();
    if let Err(error) = validate_connection_config_fields(&connection) {
        stages.push(diagnostic(
            "Configuration",
            "failed",
            error.message(),
            started,
        ));
        return Ok(stages);
    }
    stages.push(diagnostic(
        "Configuration",
        "passed",
        "Connection settings are valid",
        started,
    ));
    let supabase = (connection.engine() == Engine::Postgres)
        .then(|| cloud_postgres::supabase_endpoint(&connection.host, connection.port))
        .flatten();
    if let Some(endpoint) = supabase {
        stages.push(DiagnosticStage {
            stage: "Supabase endpoint".into(),
            status: match endpoint {
                cloud_postgres::SupabaseEndpoint::SessionPooler => "passed",
                _ => "warning",
            }
            .into(),
            message: cloud_postgres::supabase_guidance(endpoint).into(),
            recovery: String::new(),
            duration_ms: 0,
        });
    }
    if cancelled.load(Ordering::Acquire) {
        stages.push(cancelled_stage());
        return Ok(stages);
    }

    if connection.engine() != Engine::Sqlite {
        let target_host = if connection.ssh_enabled {
            connection.ssh_host.as_deref().unwrap_or_default()
        } else {
            &connection.host
        };
        let target_port = if connection.ssh_enabled {
            connection.ssh_port.unwrap_or(22)
        } else {
            connection.port
        };
        let started = Instant::now();
        let resolved = tokio::select! {
            value = tokio::time::timeout(
                Duration::from_secs(connection.connect_timeout_seconds as u64),
                tokio::net::lookup_host((target_host, target_port as u16)),
            ) => value,
            _ = wait_for_cancellation(cancelled.clone()) => {
                stages.push(cancelled_stage());
                return Ok(stages);
            }
        };
        let resolved = match resolved {
            Ok(Ok(mut addresses)) => addresses.next().is_some(),
            _ => false,
        };
        if resolved {
            stages.push(diagnostic("DNS", "passed", "Host name resolved", started));
        } else {
            stages.push(diagnostic(
                "DNS",
                "failed",
                "Host name could not be resolved within the configured timeout",
                started,
            ));
            return Ok(stages);
        }

        let started = Instant::now();
        let tcp_result = tokio::select! {
            value = tokio::time::timeout(
                Duration::from_secs(connection.connect_timeout_seconds as u64),
                tokio::net::TcpStream::connect((target_host, target_port as u16)),
            ) => value,
            _ = wait_for_cancellation(cancelled.clone()) => {
                stages.push(cancelled_stage());
                return Ok(stages);
            }
        };
        match tcp_result {
            Ok(Ok(_)) => stages.push(diagnostic(
                "TCP",
                "passed",
                "Network endpoint accepted a TCP connection",
                started,
            )),
            _ => {
                stages.push(diagnostic(
                    "TCP",
                    "failed",
                    "Network endpoint did not accept a connection within the configured timeout",
                    started,
                ));
                return Ok(stages);
            }
        }
    }

    if connection.ssh_enabled {
        stages.push(DiagnosticStage {
            stage: "SSH authentication".into(),
            status: "pending".into(),
            message: "SSH authentication will be verified without exposing key material".into(),
            recovery: "Confirm the agent is running or the vaulted key and host key are correct."
                .into(),
            duration_ms: 0,
        });
        stages.push(DiagnosticStage {
            stage: "Port forwarding".into(),
            status: "pending".into(),
            message: "The local forward and database destination will be verified".into(),
            recovery: "Confirm the database endpoint is reachable from the SSH host.".into(),
            duration_ms: 0,
        });
    }

    let tls_message = match connection.ssl_mode.as_deref() {
        Some("verify-full" | "verify_identity") => {
            "TLS encryption, CA trust, and server identity verification are required"
        }
        Some("verify-ca" | "verify_ca") => "TLS encryption and CA verification are required",
        Some("require" | "required") => "TLS encryption is required",
        _ if connection.engine() == Engine::Sqlite => "TLS is not applicable to local SQLite files",
        _ => "TLS is optional; use a verification mode for untrusted networks",
    };
    stages.push(DiagnosticStage {
        stage: "TLS negotiation".into(),
        status: if connection.engine() == Engine::Sqlite {
            "passed"
        } else {
            "pending"
        }
        .into(),
        message: tls_message.into(),
        recovery: if connection.engine() != Engine::Sqlite
            && !matches!(
                connection.ssl_mode.as_deref(),
                Some("verify-full" | "verify_identity")
            ) {
            "Use certificate and hostname verification on untrusted or cloud networks.".into()
        } else {
            String::new()
        },
        duration_ms: 0,
    });

    let (username, password) =
        credentials_for_connection(state, connection.credential_id.as_deref()).await?;
    let started = Instant::now();
    let connect_result = tokio::select! {
        value = connect_pool(
            state,
            &connection,
            connection.database_name.as_deref(),
            username.as_ref(),
            password.as_ref(),
        ) => Some(value),
        _ = wait_for_cancellation(cancelled.clone()) => None,
    };
    let Some(connect_result) = connect_result else {
        stages.push(cancelled_stage());
        return Ok(stages);
    };
    match connect_result {
        Ok((pool, _tunnel)) => {
            if connection.ssh_enabled {
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "SSH authentication")
                {
                    stage.status = "passed".into();
                    stage.message = "SSH authentication succeeded".into();
                    stage.recovery.clear();
                    stage.duration_ms = started.elapsed().as_millis();
                }
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "Port forwarding")
                {
                    stage.status = "passed".into();
                    stage.message = "SSH port forwarding reached the database endpoint".into();
                    stage.recovery.clear();
                    stage.duration_ms = started.elapsed().as_millis();
                }
            }
            if connection.engine() != Engine::Sqlite {
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "TLS negotiation")
                {
                    let tls_required = matches!(
                        connection.ssl_mode.as_deref(),
                        Some(
                            "verify-full"
                                | "verify_identity"
                                | "verify-ca"
                                | "verify_ca"
                                | "require"
                                | "required"
                        )
                    );
                    stage.status = if tls_required { "passed" } else { "warning" }.into();
                    stage.message = if tls_required {
                        "The database connection completed with the configured TLS requirement"
                    } else {
                        "The connection succeeded, but TLS verification was not required"
                    }
                    .into();
                    stage.duration_ms = started.elapsed().as_millis();
                }
            }
            let latency = pool
                .ping(connection.connect_timeout_seconds as u64)
                .await
                .unwrap_or_default();
            stages.push(DiagnosticStage {
                stage: "Database authentication".into(),
                status: "passed".into(),
                message: "Database login and a read probe succeeded".into(),
                recovery: String::new(),
                duration_ms: latency,
            });
            stages.push(DiagnosticStage {
                stage: "Privileges & write policy".into(),
                status: if connection.read_only { "passed" } else { "warning" }.into(),
                message: if connection.read_only {
                    "DB+ and the database session enforce read-only behavior"
                } else if connection.environment == "production" {
                    "Production writes are enabled; write privileges were not exercised by diagnostics"
                } else {
                    "Writes are enabled; diagnostics intentionally did not mutate data"
                }
                .into(),
                recovery: if connection.read_only {
                    String::new()
                } else {
                    "Use a least-privilege database account and enable read-only mode when writes are unnecessary.".into()
                },
                duration_ms: 0,
            });
        }
        Err(error) => {
            // The raw error stays private; only a fixed Supabase hint may be derived from it.
            let supabase_hint = supabase
                .map(|endpoint| cloud_postgres::supabase_failure_hint(endpoint, error.message()));
            for stage in stages.iter_mut().filter(|stage| stage.status == "pending") {
                stage.status = "failed".into();
                stage.message = format!(
                    "{} could not be confirmed before the connection failed",
                    stage.stage
                );
                stage.duration_ms = started.elapsed().as_millis();
            }
            stages.push(diagnostic(
                "Database authentication",
                "failed",
                "Database login, TLS negotiation, or SSH forwarding failed",
                started,
            ));
            if let (Some(hint), Some(stage)) = (supabase_hint, stages.last_mut()) {
                stage.recovery = hint.to_string();
            }
        }
    }

    Ok(stages)
}

pub fn cancel_connection_diagnostics(state: &AppState, diagnostic_id: String) -> CoreResult<bool> {
    state.cancel_operation(&diagnostic_id)
}

pub async fn verify_connection_by_id(state: &AppState, connection_id: i64) -> CoreResult<()> {
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;
    let (username, password) =
        credentials_for_connection(state, connection.credential_id.as_deref()).await?;
    connect_pool(
        state,
        &connection,
        connection.database_name.as_deref(),
        username.as_ref(),
        password.as_ref(),
    )
    .await
    .map(|_| ())
}

pub async fn verify_connection_manual(
    state: &AppState,
    connection_id: i64,
    username: String,
    password: String,
) -> CoreResult<()> {
    let username = Zeroizing::new(username);
    let password = Zeroizing::new(password);
    if username.trim().is_empty()
        || username.len() > 256
        || username.chars().any(char::is_control)
        || password.len() > 64 * 1024
    {
        return Err(CoreError::invalid("Invalid manual credentials"));
    }
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;
    connect_pool(
        state,
        &connection,
        connection.database_name.as_deref(),
        Some(&username),
        Some(&password),
    )
    .await
    .map(|_| ())
}

pub async fn get_connection_string_internal(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<String> {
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

pub async fn get_connection_string(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<String> {
    get_connection_string_internal(state, connection_id, database_name).await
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

pub async fn export_connection_profiles(
    state: &AppState,
    connection_ids: Option<Vec<i64>>,
) -> CoreResult<String> {
    let selected: Option<HashSet<i64>> = connection_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.into_iter().collect());
    if selected.as_ref().is_some_and(|ids| {
        ids.len() > MAX_CONNECTION_PROFILE_COUNT || ids.iter().any(|id| *id <= 0)
    }) {
        return Err(CoreError::invalid(
            "Connection export selection is invalid or too large",
        ));
    }

    let connections = list_connections(state).await?;
    let connections: Vec<_> = connections
        .into_iter()
        .filter(|connection| {
            selected
                .as_ref()
                .is_none_or(|ids| ids.contains(&connection.id))
        })
        .collect();
    if let Some(selected) = &selected {
        if connections.len() != selected.len() {
            return Err(CoreError::not_found(
                "One or more selected connections no longer exist",
            ));
        }
    }

    let mut profiles = Vec::with_capacity(connections.len());
    for connection in connections {
        let vault_link_hints = VaultLinkHints {
            credential_name: vault_item_name(
                &state.db,
                "credentials",
                connection.credential_id.as_deref(),
            )
            .await,
            tls_certificate_name: vault_item_name(
                &state.db,
                "tls_certificates",
                connection.tls_certificate_id.as_deref(),
            )
            .await,
            ssh_key_name: vault_item_name(&state.db, "ssh_keys", connection.ssh_key_id.as_deref())
                .await,
        };
        profiles.push(SanitizedConnectionProfile {
            name: connection.name,
            db_type: connection.db_type,
            host: connection.host,
            port: connection.port,
            database_name: connection.database_name,
            ssl_mode: connection.ssl_mode,
            ssh_enabled: connection.ssh_enabled,
            ssh_host: connection.ssh_host,
            ssh_port: connection.ssh_port,
            ssh_username: connection.ssh_username,
            ssh_host_key_policy: connection.ssh_host_key_policy,
            ssh_auth_method: connection.ssh_auth_method,
            environment: connection.environment,
            read_only: connection.read_only,
            connect_timeout_seconds: connection.connect_timeout_seconds,
            query_timeout_seconds: connection.query_timeout_seconds,
            query_row_limit: connection.query_row_limit,
            query_result_limit_bytes: connection.query_result_limit_bytes,
            idle_timeout_seconds: connection.idle_timeout_seconds,
            ssh_timeout_seconds: connection.ssh_timeout_seconds,
            cloud_provider: connection.cloud_provider,
            vault_link_hints,
        });
    }

    serde_json::to_string_pretty(&ConnectionProfileBundle {
        format: "dbplus.connection-profiles".to_string(),
        version: CONNECTION_PROFILE_BUNDLE_VERSION,
        profiles,
    })
    .map_err(|_| CoreError::other("Failed to serialize connection profiles"))
}

pub async fn import_connection_profiles(
    state: &AppState,
    content: String,
    relink_vault_items: bool,
) -> CoreResult<ConnectionProfileImportResult> {
    if content.is_empty() || content.len() > MAX_CONNECTION_PROFILE_IMPORT_BYTES {
        return Err(CoreError::invalid(
            "Connection profile bundle must be between 1 byte and 1 MiB",
        ));
    }
    let bundle: ConnectionProfileBundle = serde_json::from_str(&content)
        .map_err(|_| CoreError::invalid("Connection profile bundle is invalid"))?;
    if bundle.format != "dbplus.connection-profiles"
        || bundle.version != CONNECTION_PROFILE_BUNDLE_VERSION
    {
        return Err(CoreError::invalid(
            "Unsupported connection profile bundle format or version",
        ));
    }
    if bundle.profiles.is_empty() || bundle.profiles.len() > MAX_CONNECTION_PROFILE_COUNT {
        return Err(CoreError::other(
            "Connection profile bundle must contain between 1 and 1000 profiles",
        ));
    }

    let mut used_names: HashSet<String> = list_connections(state)
        .await?
        .into_iter()
        .map(|connection| connection.name.to_lowercase())
        .collect();
    let mut candidates = Vec::with_capacity(bundle.profiles.len());
    let mut result = ConnectionProfileImportResult {
        imported: 0,
        relinked_credentials: 0,
        relinked_tls_profiles: 0,
        relinked_ssh_keys: 0,
        needs_secret_relink: 0,
    };

    for profile in bundle.profiles {
        for hint in [
            profile.vault_link_hints.credential_name.as_deref(),
            profile.vault_link_hints.tls_certificate_name.as_deref(),
            profile.vault_link_hints.ssh_key_name.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if hint.is_empty() || hint.len() > 128 || hint.chars().any(char::is_control) {
                return Err(CoreError::other(
                    "Connection profile contains an invalid vault link hint",
                ));
            }
        }

        let credential_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "credentials",
                profile.vault_link_hints.credential_name.as_deref(),
            )
            .await
        } else {
            None
        };
        let tls_certificate_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "tls_certificates",
                profile.vault_link_hints.tls_certificate_name.as_deref(),
            )
            .await
        } else {
            None
        };
        let ssh_key_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "ssh_keys",
                profile.vault_link_hints.ssh_key_name.as_deref(),
            )
            .await
        } else {
            None
        };
        result.relinked_credentials += usize::from(credential_id.is_some());
        result.relinked_tls_profiles += usize::from(tls_certificate_id.is_some());
        result.relinked_ssh_keys += usize::from(ssh_key_id.is_some());
        let needs_relink = (profile.vault_link_hints.credential_name.is_some()
            && credential_id.is_none())
            || (profile.vault_link_hints.tls_certificate_name.is_some()
                && tls_certificate_id.is_none())
            || (profile.vault_link_hints.ssh_key_name.is_some() && ssh_key_id.is_none());
        result.needs_secret_relink += usize::from(needs_relink);

        let base_name = profile.name.trim();
        let mut imported_name = base_name.to_string();
        let mut suffix = 2;
        while used_names.contains(&imported_name.to_lowercase()) {
            imported_name = format!("{base_name} (imported {suffix})");
            suffix += 1;
        }
        used_names.insert(imported_name.to_lowercase());

        let ssh_enabled =
            profile.ssh_enabled && (profile.ssh_auth_method == "agent" || ssh_key_id.is_some());
        let candidate = Connection {
            id: 0,
            name: imported_name,
            db_type: profile.db_type,
            host: profile.host,
            port: profile.port,
            database_name: profile.database_name,
            credential_id,
            ssl_mode: profile.ssl_mode,
            tls_certificate_id,
            ssh_enabled,
            ssh_host: profile.ssh_host,
            ssh_port: profile.ssh_port,
            ssh_username: profile.ssh_username,
            ssh_key_id,
            ssh_host_key_policy: profile.ssh_host_key_policy,
            ssh_auth_method: profile.ssh_auth_method,
            environment: profile.environment,
            read_only: profile.read_only,
            connect_timeout_seconds: profile.connect_timeout_seconds,
            query_timeout_seconds: profile.query_timeout_seconds,
            query_row_limit: profile.query_row_limit,
            query_result_limit_bytes: profile.query_result_limit_bytes,
            idle_timeout_seconds: profile.idle_timeout_seconds,
            ssh_timeout_seconds: profile.ssh_timeout_seconds,
            cloud_provider: profile.cloud_provider,
            last_opened_at: None,
            created_at: String::new(),
        };
        validate_connection_config_fields(&candidate)?;
        candidates.push(candidate);
    }

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|_| CoreError::other("Failed to start connection profile import"))?;
    for candidate in &candidates {
        insert_connection_record(&mut *transaction, candidate).await?;
        result.imported += 1;
    }
    transaction
        .commit()
        .await
        .map_err(|_| CoreError::other("Failed to commit connection profile import"))?;
    Ok(result)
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

#[cfg(test)]
mod tests {
    use super::{
        validate_connection_config_fields, Connection, ConnectionProfileBundle,
        SanitizedConnectionProfile, VaultLinkHints, CONNECTION_PROFILE_BUNDLE_VERSION,
    };

    fn valid_connection() -> Connection {
        Connection {
            id: 1,
            name: "Test".into(),
            db_type: "postgres".into(),
            host: "db.example.com".into(),
            port: 5432,
            database_name: Some("app".into()),
            credential_id: None,
            ssl_mode: Some("verify-full".into()),
            tls_certificate_id: None,
            ssh_enabled: false,
            ssh_host: None,
            ssh_port: None,
            ssh_username: None,
            ssh_key_id: None,
            ssh_host_key_policy: Some("strict".into()),
            ssh_auth_method: "key".into(),
            environment: "production".into(),
            read_only: true,
            connect_timeout_seconds: 15,
            query_timeout_seconds: 120,
            query_row_limit: 10_000,
            query_result_limit_bytes: 10 * 1024 * 1024,
            idle_timeout_seconds: 600,
            ssh_timeout_seconds: 10,
            cloud_provider: Some("aws-rds".into()),
            last_opened_at: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn production_cloud_connection_requires_identity_verification() {
        let mut connection = valid_connection();
        assert!(validate_connection_config_fields(&connection).is_ok());
        connection.ssl_mode = Some("require".into());
        assert!(validate_connection_config_fields(&connection).is_err());
    }

    #[test]
    fn timeout_and_ssh_auth_inputs_are_bounded() {
        let mut connection = valid_connection();
        connection.connect_timeout_seconds = 121;
        assert!(validate_connection_config_fields(&connection).is_err());

        connection.connect_timeout_seconds = 15;
        connection.ssh_enabled = true;
        connection.ssh_host = Some("bastion.example.com".into());
        connection.ssh_port = Some(22);
        connection.ssh_username = Some("deploy".into());
        connection.ssh_auth_method = "agent".into();
        assert!(validate_connection_config_fields(&connection).is_ok());
    }

    #[test]
    fn sql_server_and_oracle_profiles_use_engine_specific_tls_rules() {
        let mut connection = valid_connection();
        connection.db_type = "mssql".into();
        connection.port = 1433;
        connection.ssl_mode = Some("required".into());
        connection.cloud_provider = Some("azure".into());
        assert!(validate_connection_config_fields(&connection).is_ok());

        connection.db_type = "oracle".into();
        connection.port = 1521;
        connection.database_name = Some("FREEPDB1".into());
        connection.cloud_provider = Some("oracle-cloud".into());
        assert!(validate_connection_config_fields(&connection).is_ok());
        connection.database_name = None;
        assert!(validate_connection_config_fields(&connection).is_err());
    }

    #[test]
    fn sanitized_profile_schema_rejects_secret_fields() {
        let profile = SanitizedConnectionProfile {
            name: "Imported".into(),
            db_type: "postgres".into(),
            host: "db.example.com".into(),
            port: 5432,
            database_name: Some("app".into()),
            ssl_mode: Some("verify-full".into()),
            ssh_enabled: false,
            ssh_host: None,
            ssh_port: None,
            ssh_username: None,
            ssh_host_key_policy: Some("strict".into()),
            ssh_auth_method: "key".into(),
            environment: "development".into(),
            read_only: true,
            connect_timeout_seconds: 15,
            query_timeout_seconds: 120,
            query_row_limit: 10_000,
            query_result_limit_bytes: 10 * 1024 * 1024,
            idle_timeout_seconds: 600,
            ssh_timeout_seconds: 10,
            cloud_provider: None,
            vault_link_hints: VaultLinkHints {
                credential_name: Some("Local login".into()),
                tls_certificate_name: None,
                ssh_key_name: None,
            },
        };
        let bundle = ConnectionProfileBundle {
            format: "dbplus.connection-profiles".into(),
            version: CONNECTION_PROFILE_BUNDLE_VERSION,
            profiles: vec![profile],
        };
        let serialized = serde_json::to_string(&bundle).unwrap();
        assert!(!serialized.contains("credential_id"));
        assert!(!serialized.contains("password"));

        let mut value: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        value["profiles"][0]["password"] = serde_json::Value::String("must-not-import".into());
        assert!(serde_json::from_value::<ConnectionProfileBundle>(value).is_err());
    }
}
