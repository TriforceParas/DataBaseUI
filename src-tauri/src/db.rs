use crate::commands::tls::TlsMaterial;
use sqlx::{
    migrate::MigrateDatabase,
    mysql::{MySqlConnectOptions, MySqlPoolOptions},
    postgres::{PgConnectOptions, PgPoolOptions},
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    MySql, Pool, Postgres, Sqlite,
};
use std::fs;
use std::str::FromStr;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::RwLock;
use tokio::process::Child;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use zeroize::Zeroizing;

type SqlServerClient = tiberius::Client<Compat<tokio::net::TcpStream>>;

#[derive(Clone)]
pub enum PoolWrapper {
    Mysql(Pool<MySql>),
    Postgres(Pool<Postgres>),
    Sqlite(Pool<Sqlite>),
    Mssql(Arc<Mutex<SqlServerClient>>),
    Oracle(Arc<std::sync::Mutex<oracle::Connection>>),
}

impl PoolWrapper {
    pub fn engine_name(&self) -> &'static str {
        match self {
            PoolWrapper::Mysql(_) => "mysql",
            PoolWrapper::Postgres(_) => "postgres",
            PoolWrapper::Sqlite(_) => "sqlite",
            PoolWrapper::Mssql(_) => "mssql",
            PoolWrapper::Oracle(_) => "oracle",
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn new(
        connection_string: Option<&str>,
        db_type: &str,
        host: &str,
        port: i32,
        database_name: Option<&str>,
        username: Option<&str>,
        password: Option<&str>,
        ssl_mode: Option<&str>,
        tls: &TlsMaterial,
        connect_timeout_seconds: u64,
        idle_timeout_seconds: u64,
        read_only: bool,
    ) -> Result<Self, String> {
        let connect_timeout = Duration::from_secs(connect_timeout_seconds);
        let idle_timeout = Duration::from_secs(idle_timeout_seconds);
        if db_type == "mssql" {
            let username =
                username.ok_or_else(|| "SQL Server requires a database username".to_string())?;
            let password =
                password.ok_or_else(|| "SQL Server requires a database password".to_string())?;
            let mut config = tiberius::Config::new();
            config.host(host);
            config.port(port as u16);
            if let Some(database_name) = database_name.filter(|value| !value.is_empty()) {
                config.database(database_name);
            }
            config.authentication(tiberius::AuthMethod::sql_server(username, password));
            config.encryption(tiberius::EncryptionLevel::Required);
            if ssl_mode == Some("trust-server-certificate") {
                config.trust_cert();
            }
            let tcp = tokio::time::timeout(
                connect_timeout,
                tokio::net::TcpStream::connect(config.get_addr()),
            )
            .await
            .map_err(|_| {
                format!("SQL Server connection timed out after {connect_timeout_seconds} seconds")
            })?
            .map_err(|_| "SQL Server network connection failed".to_string())?;
            tcp.set_nodelay(true)
                .map_err(|_| "Failed to configure the SQL Server network connection".to_string())?;
            let client = tokio::time::timeout(
                connect_timeout,
                tiberius::Client::connect(config, tcp.compat_write()),
            )
            .await
            .map_err(|_| {
                format!("SQL Server login timed out after {connect_timeout_seconds} seconds")
            })?
            .map_err(|_| "SQL Server authentication or TLS negotiation failed".to_string())?;
            Ok(PoolWrapper::Mssql(Arc::new(Mutex::new(client))))
        } else if db_type == "oracle" {
            let username =
                username.ok_or_else(|| "Oracle requires a database username".to_string())?;
            let password =
                password.ok_or_else(|| "Oracle requires a database password".to_string())?;
            let service_name = database_name
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "Oracle requires a service name".to_string())?;
            let protocol = if ssl_mode == Some("required") {
                "tcps"
            } else {
                "tcp"
            };
            let connect_string = format!("{protocol}://{host}:{port}/{service_name}");
            let username = Zeroizing::new(username.to_string());
            let password = Zeroizing::new(password.to_string());
            let task = tokio::task::spawn_blocking(move || {
                oracle::Connection::connect(username.as_str(), password.as_str(), connect_string)
                    .map_err(|_| {
                        "Oracle authentication, client initialization, or TLS negotiation failed"
                            .to_string()
                    })
            });
            let connection = tokio::time::timeout(connect_timeout, task)
                .await
                .map_err(|_| {
                    format!("Oracle connection timed out after {connect_timeout_seconds} seconds")
                })?
                .map_err(|_| "Oracle connection worker failed".to_string())??;
            Ok(PoolWrapper::Oracle(Arc::new(std::sync::Mutex::new(
                connection,
            ))))
        } else if connection_string.is_some_and(|value| value.starts_with("mysql")) {
            let connection_string = connection_string
                .ok_or_else(|| "Missing MySQL connection configuration".to_string())?;
            let mut options = MySqlConnectOptions::from_str(connection_string)
                .map_err(|_| "Invalid MySQL connection configuration".to_string())?;
            if let Some(ca) = &tls.ca_certificate {
                options = options.ssl_ca_from_pem(ca.as_bytes().to_vec());
            }
            if let Some(cert) = &tls.client_certificate {
                options = options.ssl_client_cert_from_pem(cert.as_bytes());
            }
            if let Some(key) = &tls.client_key {
                options = options.ssl_client_key_from_pem(key.as_bytes());
            }
            let pool_options = MySqlPoolOptions::new()
                .max_connections(5)
                .acquire_timeout(connect_timeout)
                .idle_timeout(Some(idle_timeout))
                .after_connect(move |connection, _metadata| {
                    Box::pin(async move {
                        if read_only {
                            sqlx::query("SET SESSION TRANSACTION READ ONLY")
                                .execute(connection)
                                .await?;
                        }
                        Ok(())
                    })
                });
            let pool = tokio::time::timeout(connect_timeout, pool_options.connect_with(options))
                .await
                .map_err(|_| {
                    format!("MySQL connection timed out after {connect_timeout_seconds} seconds")
                })?
                .map_err(|error| format!("MySQL connection failed: {error}"))?;
            Ok(PoolWrapper::Mysql(pool))
        } else if connection_string.is_some_and(|value| value.starts_with("postgres")) {
            let connection_string = connection_string
                .ok_or_else(|| "Missing PostgreSQL connection configuration".to_string())?;
            let mut options = PgConnectOptions::from_str(connection_string)
                .map_err(|_| "Invalid PostgreSQL connection configuration".to_string())?;
            if let Some(ca) = &tls.ca_certificate {
                options = options.ssl_root_cert_from_pem(ca.as_bytes().to_vec());
            }
            if let Some(cert) = &tls.client_certificate {
                options = options.ssl_client_cert_from_pem(cert.as_bytes());
            }
            if let Some(key) = &tls.client_key {
                options = options.ssl_client_key_from_pem(key.as_bytes());
            }
            let pool_options = PgPoolOptions::new()
                .max_connections(5)
                .acquire_timeout(connect_timeout)
                .idle_timeout(Some(idle_timeout))
                .after_connect(move |connection, _metadata| {
                    Box::pin(async move {
                        if read_only {
                            sqlx::query("SET default_transaction_read_only = on")
                                .execute(connection)
                                .await?;
                        }
                        Ok(())
                    })
                });
            let pool = tokio::time::timeout(connect_timeout, pool_options.connect_with(options))
                .await
                .map_err(|_| {
                    format!(
                        "PostgreSQL connection timed out after {connect_timeout_seconds} seconds"
                    )
                })?
                .map_err(|error| format!("PostgreSQL connection failed: {error}"))?;
            Ok(PoolWrapper::Postgres(pool))
        } else {
            let connection_string = connection_string
                .ok_or_else(|| "Missing SQLite connection configuration".to_string())?;
            let options = SqliteConnectOptions::from_str(connection_string)
                .map_err(|_| "Invalid SQLite connection configuration".to_string())?;
            let pool_options = SqlitePoolOptions::new()
                .max_connections(5)
                .acquire_timeout(connect_timeout)
                .idle_timeout(Some(idle_timeout))
                .after_connect(move |connection, _metadata| {
                    Box::pin(async move {
                        if read_only {
                            sqlx::query("PRAGMA query_only = ON")
                                .execute(connection)
                                .await?;
                        }
                        Ok(())
                    })
                });
            let pool = tokio::time::timeout(connect_timeout, pool_options.connect_with(options))
                .await
                .map_err(|_| {
                    format!("SQLite connection timed out after {connect_timeout_seconds} seconds")
                })?
                .map_err(|error| format!("SQLite connection failed: {error}"))?;
            Ok(PoolWrapper::Sqlite(pool))
        }
    }

    pub async fn ping(&self, timeout_seconds: u64) -> Result<u128, String> {
        let started = std::time::Instant::now();
        let ping = async {
            match self {
                PoolWrapper::Mysql(pool) => sqlx::query("SELECT 1").execute(pool).await.map(|_| ()),
                PoolWrapper::Postgres(pool) => {
                    sqlx::query("SELECT 1").execute(pool).await.map(|_| ())
                }
                PoolWrapper::Sqlite(pool) => {
                    sqlx::query("SELECT 1").execute(pool).await.map(|_| ())
                }
                PoolWrapper::Mssql(client) => {
                    let mut client = client.lock().await;
                    let result = client
                        .simple_query("SELECT 1")
                        .await
                        .map_err(|_| {
                            sqlx::Error::Protocol("SQL Server health check failed".into())
                        })?
                        .into_results()
                        .await
                        .map(|_| ())
                        .map_err(|_| {
                            sqlx::Error::Protocol("SQL Server health check failed".into())
                        });
                    result
                }
                PoolWrapper::Oracle(connection) => {
                    let connection = connection.clone();
                    tokio::task::spawn_blocking(move || {
                        let connection = connection.lock().map_err(|_| {
                            sqlx::Error::Protocol("Oracle session lock failed".into())
                        })?;
                        connection
                            .query_row_as::<i32>("SELECT 1 FROM DUAL", &[])
                            .map(|_| ())
                            .map_err(|_| sqlx::Error::Protocol("Oracle health check failed".into()))
                    })
                    .await
                    .map_err(|_| sqlx::Error::Protocol("Oracle health worker failed".into()))?
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(timeout_seconds), ping)
            .await
            .map_err(|_| "Connection health check timed out".to_string())?
            .map_err(|_| "The database connection is unavailable".to_string())?;
        Ok(started.elapsed().as_millis())
    }
}

#[derive(Clone)]
pub struct Session {
    #[allow(dead_code)]
    pub id: String,
    pub connection_id: i64,
    pub database_name: Option<String>,
    pub pool: PoolWrapper,
    /// Keeps an SSH forwarding process alive for the lifetime of this session.
    #[allow(dead_code)]
    pub tunnel: Option<Arc<Mutex<Child>>>,
    pub read_only: bool,
    pub query_timeout_seconds: u64,
    pub query_row_limit: usize,
    pub query_result_limit_bytes: usize,
    pub environment: String,
    #[allow(dead_code)]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

pub struct SessionManager {
    sessions: RwLock<HashMap<String, Session>>,
}

pub struct NewSession {
    pub connection_id: i64,
    pub database_name: Option<String>,
    pub pool: PoolWrapper,
    pub tunnel: Option<Arc<Mutex<Child>>>,
    pub read_only: bool,
    pub query_timeout_seconds: u64,
    pub query_row_limit: usize,
    pub query_result_limit_bytes: usize,
    pub environment: String,
}

impl SessionManager {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    pub fn create_session(&self, config: NewSession) -> String {
        let NewSession {
            connection_id,
            database_name,
            pool,
            tunnel,
            read_only,
            query_timeout_seconds,
            query_row_limit,
            query_result_limit_bytes,
            environment,
        } = config;
        let id = format!("session:{}", uuid::Uuid::new_v4());
        let session = Session {
            id: id.clone(),
            connection_id,
            database_name,
            pool,
            tunnel,
            read_only,
            query_timeout_seconds,
            query_row_limit,
            query_result_limit_bytes,
            environment,
            created_at: chrono::Utc::now(),
        };
        self.sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.clone(), session);
        id
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.sessions
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .cloned()
    }

    pub fn find_session(&self, connection_id: i64, database_name: Option<&str>) -> Option<String> {
        self.sessions
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .find(|(_, session)| {
                session.connection_id == connection_id
                    && session.database_name.as_deref() == database_name
            })
            .map(|(id, _)| id.clone())
    }

    #[allow(dead_code)]
    pub fn remove_session(&self, id: &str) {
        self.sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
    }
}

pub async fn get_connection(
    state: &AppState,
    connection_string: &str,
) -> Result<PoolWrapper, String> {
    if connection_string.starts_with("session:") {
        if let Some(session) = state.sessions.get_session(connection_string) {
            return Ok(session.pool);
        }
        return Err("Session expired or invalid".to_string());
    }
    Err(
        "Raw database connection strings are not accepted; an active session is required"
            .to_string(),
    )
}

pub async fn get_write_connection(
    state: &AppState,
    session_id: &str,
) -> Result<PoolWrapper, String> {
    let session = state
        .sessions
        .get_session(session_id)
        .ok_or_else(|| "Session expired or invalid".to_string())?;
    if session.read_only {
        return Err(
            "This connection is read-only; write operations are blocked by DB+".to_string(),
        );
    }
    Ok(session.pool)
}

#[derive(Clone, Debug)]
pub struct SessionPolicy {
    pub read_only: bool,
    pub environment: String,
    pub query_timeout_seconds: u64,
    pub query_row_limit: usize,
    pub query_result_limit_bytes: usize,
}

pub fn get_session_policy(state: &AppState, session_id: &str) -> Result<SessionPolicy, String> {
    let session = state
        .sessions
        .get_session(session_id)
        .ok_or_else(|| "Session expired or invalid".to_string())?;
    Ok(SessionPolicy {
        read_only: session.read_only,
        environment: session.environment,
        query_timeout_seconds: session.query_timeout_seconds,
        query_row_limit: session.query_row_limit,
        query_result_limit_bytes: session.query_result_limit_bytes,
    })
}

pub struct AppState {
    pub db: Pool<Sqlite>,
    pub sessions: SessionManager,
    manual_credentials: RwLock<HashMap<String, ManualCredentials>>,
    window_errors: RwLock<HashMap<String, WindowError>>,
    cancellable_operations: RwLock<HashMap<String, (Arc<AtomicBool>, std::time::Instant)>>,
}

pub struct ManualCredentials {
    pub username: Zeroizing<String>,
    pub password: Zeroizing<String>,
    created_at: std::time::Instant,
}

#[derive(Clone, serde::Serialize)]
pub struct WindowError {
    pub title: String,
    pub message: String,
}

impl AppState {
    pub fn new(db: Pool<Sqlite>) -> Self {
        Self {
            db,
            sessions: SessionManager::new(),
            manual_credentials: RwLock::new(HashMap::new()),
            window_errors: RwLock::new(HashMap::new()),
            cancellable_operations: RwLock::new(HashMap::new()),
        }
    }

    pub fn store_manual_credentials(
        &self,
        window_label: String,
        username: String,
        password: String,
    ) {
        let mut credentials = self
            .manual_credentials
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        credentials.retain(|_, value| value.created_at.elapsed().as_secs() < 300);
        if credentials.len() >= 32 {
            credentials.clear();
        }
        credentials.insert(
            window_label,
            ManualCredentials {
                username: Zeroizing::new(username),
                password: Zeroizing::new(password),
                created_at: std::time::Instant::now(),
            },
        );
    }

    pub fn take_manual_credentials(&self, window_label: &str) -> Option<ManualCredentials> {
        self.manual_credentials
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(window_label)
            .filter(|value| value.created_at.elapsed().as_secs() < 300)
    }

    pub fn store_window_error(&self, window_label: String, title: String, message: String) {
        let mut errors = self
            .window_errors
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if errors.len() >= 32 {
            errors.clear();
        }
        errors.insert(window_label, WindowError { title, message });
    }

    pub fn take_window_error(&self, window_label: &str) -> Option<WindowError> {
        self.window_errors
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(window_label)
    }

    pub fn start_cancellable_operation(&self, id: &str) -> Result<Arc<AtomicBool>, String> {
        uuid::Uuid::parse_str(id).map_err(|_| "Invalid operation ID".to_string())?;
        let mut operations = self
            .cancellable_operations
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        operations.retain(|_, (_, created)| created.elapsed().as_secs() < 15 * 60);
        if operations.len() >= 64 || operations.contains_key(id) {
            return Err("Too many active operations or duplicate operation ID".to_string());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        operations.insert(
            id.to_string(),
            (cancelled.clone(), std::time::Instant::now()),
        );
        Ok(cancelled)
    }

    pub fn cancel_operation(&self, id: &str) -> Result<bool, String> {
        uuid::Uuid::parse_str(id).map_err(|_| "Invalid operation ID".to_string())?;
        let operations = self
            .cancellable_operations
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cancelled, _)) = operations.get(id) {
            cancelled.store(true, Ordering::Release);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn finish_operation(&self, id: &str) {
        self.cancellable_operations
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
    }
}

pub async fn init_db<R: Runtime>(app: &AppHandle<R>) -> Result<Pool<Sqlite>, String> {
    let app_data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;

    if !app_data_dir.exists() {
        fs::create_dir_all(&app_data_dir).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&app_data_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Failed to secure application data directory: {}", e))?;
    }

    let db_path = app_data_dir.join("app_data.db");
    let db_url = format!("sqlite://{}", db_path.to_string_lossy());

    if !Sqlite::database_exists(&db_url).await.unwrap_or(false) {
        Sqlite::create_database(&db_url)
            .await
            .map_err(|e| format!("Failed to create database: {}", e))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&db_path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Failed to secure application database: {}", e))?;
    }

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .after_connect(|connection, _metadata| {
            Box::pin(async move {
                sqlx::query("PRAGMA foreign_keys = ON")
                    .execute(&mut *connection)
                    .await?;
                sqlx::query("PRAGMA secure_delete = ON")
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .connect(&db_url)
        .await
        .map_err(|e| format!("Failed to connect to database: {}", e))?;

    // Create credentials table first (since connections references it)
    create_table_schema(
        &pool,
        "credentials",
        "CREATE TABLE IF NOT EXISTS credentials (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            username TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    create_table_schema(
        &pool,
        "ssh_keys",
        "CREATE TABLE IF NOT EXISTS ssh_keys (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            public_key_fingerprint TEXT,
            is_encrypted INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    let _ = sqlx::query("ALTER TABLE ssh_keys ADD COLUMN is_encrypted INTEGER NOT NULL DEFAULT 0")
        .execute(&pool)
        .await;

    create_table_schema(
        &pool,
        "tls_certificates",
        "CREATE TABLE IF NOT EXISTS tls_certificates (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            has_ca_certificate INTEGER NOT NULL DEFAULT 0,
            has_client_certificate INTEGER NOT NULL DEFAULT 0,
            has_client_key INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    // Check if connections table has old schema (connection_string column)
    let connections_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='connections'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None)
    .unwrap_or_default();

    let needs_migration = connections_sql.contains("connection_string");

    if needs_migration && !connections_sql.is_empty() {
        println!("Migrating connections to new schema...");

        // Rename old table
        let _ = sqlx::query("DROP TABLE IF EXISTS connections_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE connections RENAME TO connections_old")
            .execute(&pool)
            .await;
    }

    // Create new connections table
    create_table_schema(
        &pool,
        "connections",
        "CREATE TABLE IF NOT EXISTS connections (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            db_type TEXT NOT NULL DEFAULT 'mysql',
            host TEXT NOT NULL DEFAULT 'localhost',
            port INTEGER NOT NULL DEFAULT 3306,
            database_name TEXT,
            credential_id TEXT,
            ssl_mode TEXT,
            tls_certificate_id TEXT,
            ssh_enabled INTEGER NOT NULL DEFAULT 0,
            ssh_host TEXT,
            ssh_port INTEGER DEFAULT 22,
            ssh_username TEXT,
            ssh_key_id TEXT,
            ssh_host_key_policy TEXT DEFAULT 'strict',
            ssh_auth_method TEXT NOT NULL DEFAULT 'key',
            environment TEXT NOT NULL DEFAULT 'development',
            read_only INTEGER NOT NULL DEFAULT 0,
            connect_timeout_seconds INTEGER NOT NULL DEFAULT 15,
            query_timeout_seconds INTEGER NOT NULL DEFAULT 120,
            query_row_limit INTEGER NOT NULL DEFAULT 10000,
            query_result_limit_bytes INTEGER NOT NULL DEFAULT 10485760,
            idle_timeout_seconds INTEGER NOT NULL DEFAULT 600,
            ssh_timeout_seconds INTEGER NOT NULL DEFAULT 10,
            cloud_provider TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(credential_id) REFERENCES credentials(id) ON DELETE SET NULL,
            FOREIGN KEY(ssh_key_id) REFERENCES ssh_keys(id) ON DELETE SET NULL,
            FOREIGN KEY(tls_certificate_id) REFERENCES tls_certificates(id) ON DELETE SET NULL
        );",
    )
    .await?;

    // Add SSH metadata to existing installations without rebuilding connections.
    for migration in [
        "ALTER TABLE connections ADD COLUMN ssh_enabled INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE connections ADD COLUMN ssh_host TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_port INTEGER DEFAULT 22",
        "ALTER TABLE connections ADD COLUMN ssh_username TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_key_id TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_host_key_policy TEXT DEFAULT 'strict'",
        "ALTER TABLE connections ADD COLUMN tls_certificate_id TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_auth_method TEXT NOT NULL DEFAULT 'key'",
        "ALTER TABLE connections ADD COLUMN environment TEXT NOT NULL DEFAULT 'development'",
        "ALTER TABLE connections ADD COLUMN read_only INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE connections ADD COLUMN connect_timeout_seconds INTEGER NOT NULL DEFAULT 15",
        "ALTER TABLE connections ADD COLUMN query_timeout_seconds INTEGER NOT NULL DEFAULT 120",
        "ALTER TABLE connections ADD COLUMN query_row_limit INTEGER NOT NULL DEFAULT 10000",
        "ALTER TABLE connections ADD COLUMN query_result_limit_bytes INTEGER NOT NULL DEFAULT 10485760",
        "ALTER TABLE connections ADD COLUMN idle_timeout_seconds INTEGER NOT NULL DEFAULT 600",
        "ALTER TABLE connections ADD COLUMN ssh_timeout_seconds INTEGER NOT NULL DEFAULT 10",
        "ALTER TABLE connections ADD COLUMN cloud_provider TEXT",
    ] {
        let _ = sqlx::query(migration).execute(&pool).await;
    }

    // Migrate old connections if needed
    if needs_migration {
        let old_conns: Vec<(i64, String, String, String)> = sqlx::query_as(
            "SELECT id, name, connection_string, datetime(created_at) as created_at FROM connections_old"
        )
        .fetch_all(&pool)
        .await
        .unwrap_or_default();

        for (id, name, conn_str, created_at) in old_conns {
            // Parse connection string to extract parts
            let (db_type, host, port, database_name) = parse_connection_string(&conn_str);

            let _ = sqlx::query(
                "INSERT INTO connections (id, name, db_type, host, port, database_name, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)"
            )
            .bind(id)
            .bind(&name)
            .bind(&db_type)
            .bind(&host)
            .bind(port)
            .bind(&database_name)
            .bind(&created_at)
            .execute(&pool)
            .await;

            println!(
                "Migrated connection '{}' (credentials lost - please re-add)",
                name
            );
        }

        let _ = sqlx::query("DROP TABLE connections_old")
            .execute(&pool)
            .await;
        println!("Connection migration completed.");
    }

    // Cleanup any stale migration tables from previous runs
    let _ = sqlx::query("DROP TABLE IF EXISTS tags_old")
        .execute(&pool)
        .await;
    let _ = sqlx::query("DROP TABLE IF EXISTS table_tags_old")
        .execute(&pool)
        .await;

    create_table_schema(
        &pool,
        "tags",
        "CREATE TABLE IF NOT EXISTS tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            connection_id INTEGER,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Migration: Check if tags table has the connection_id column
    // We check the actual SQL definition of the table
    let tags_table_sql: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type='table' AND name='tags'")
            .fetch_one(&pool)
            .await
            .unwrap_or_default();

    // Check if connection_id column exists OR if it points to the stale connections_old table
    if !tags_table_sql.contains("connection_id") || tags_table_sql.contains("connections_old") {
        println!("Migrating tags schema...");

        // 1. Rename existing table
        let _ = sqlx::query("DROP TABLE IF EXISTS tags_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE tags RENAME TO tags_old")
            .execute(&pool)
            .await;

        // 2. Create new table with correct schema
        create_table_schema(
            &pool,
            "tags",
            "CREATE TABLE IF NOT EXISTS tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                color TEXT NOT NULL,
                connection_id INTEGER,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        // 3. Copy data
        // Old table only had name and color, and likely created_at.
        // We copy what we can. Newly added columns connection_id and database_name will be NULL.
        let _ = sqlx::query(
            "INSERT INTO tags (id, name, color, created_at)
             SELECT id, name, color, created_at FROM tags_old",
        )
        .execute(&pool)
        .await;

        // 4. Drop old table
        let _ = sqlx::query("DROP TABLE tags_old").execute(&pool).await;
        println!("Migration of tags completed.");
    }

    create_table_schema(
        &pool,
        "table_tags",
        "CREATE TABLE IF NOT EXISTS table_tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            table_name TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT NOT NULL,
            tag_id INTEGER NOT NULL,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
            FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE,
            UNIQUE(table_name, connection_id, database_name, tag_id)
        );",
    )
    .await?;

    // Migration: Check if table_tags has the correct UNIQUE constraint
    // We check the actual SQL definition of the table
    let table_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='table_tags'",
    )
    .fetch_one(&pool)
    .await
    .unwrap_or_default();

    // The target unique constraint string we expect
    let expected_unique = "UNIQUE(table_name, connection_id, database_name, tag_id)";

    // Also check if database_name column exists (for the data copy part)
    // If table exists but doesn't have our unique constraint OR doesn't have the column (though unsafe to rely just on column if constraint is wrong)
    // Simplest robust check: if SQL doesn't contain our expected unique string, Re-create.

    // Normalizing string for check (simple contains)
    if !table_sql
        .replace(" ", "")
        .contains(&expected_unique.replace(" ", ""))
        || table_sql.contains("tags_old")
        || table_sql.contains("connections_old")
    {
        println!("Migrating table_tags schema...");

        // 1. Rename existing table
        let _ = sqlx::query("DROP TABLE IF EXISTS table_tags_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE table_tags RENAME TO table_tags_old")
            .execute(&pool)
            .await;

        // 2. Create new table with correct schema
        create_table_schema(
            &pool,
            "table_tags",
            "CREATE TABLE IF NOT EXISTS table_tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                table_name TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT NOT NULL,
                tag_id INTEGER NOT NULL,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
                FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE,
                UNIQUE(table_name, connection_id, database_name, tag_id)
            );",
        )
        .await?;

        // 3. Copy data
        // Check if old table has database_name column to decide how to copy
        let has_db_col_old: i32 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pragma_table_info('table_tags_old') WHERE name='database_name'",
        )
        .fetch_one(&pool)
        .await
        .unwrap_or(0);

        if has_db_col_old > 0 {
            // Old table has column, copy it directly
            let _ = sqlx::query(
                "INSERT INTO table_tags (id, table_name, connection_id, tag_id, database_name)
                 SELECT id, table_name, connection_id, tag_id, database_name FROM table_tags_old",
            )
            .execute(&pool)
            .await;
        } else {
            // Old table does NOT have column, default to empty string
            let _ = sqlx::query(
                "INSERT INTO table_tags (id, table_name, connection_id, tag_id, database_name)
                 SELECT id, table_name, connection_id, tag_id, '' FROM table_tags_old",
            )
            .execute(&pool)
            .await;
        }

        // 4. Drop old table
        let _ = sqlx::query("DROP TABLE table_tags_old")
            .execute(&pool)
            .await;
        println!("Migration of table_tags completed.");
    }

    // Migration: Check if saved_queries has database_name column
    let sq_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='saved_queries'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or_default()
    .unwrap_or_default();

    if !sq_sql.contains("database_name") {
        println!("Migrating saved_queries schema (adding database_name)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_queries_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_queries RENAME TO saved_queries_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_queries",
            "CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                query TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_queries (id, name, query, connection_id, created_at)
             SELECT id, name, query, connection_id, created_at FROM saved_queries_old",
        )
        .execute(&pool)
        .await;

        let _ = sqlx::query("DROP TABLE saved_queries_old")
            .execute(&pool)
            .await;
    } else if sq_sql.contains("connections_old") {
        println!("Migrating saved_queries schema (fixing stale foreign key)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_queries_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_queries RENAME TO saved_queries_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_queries",
            "CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                query TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_queries (id, name, query, connection_id, database_name, created_at)
             SELECT id, name, query, connection_id, database_name, created_at FROM saved_queries_old"
        ).execute(&pool).await;

        let _ = sqlx::query("DROP TABLE saved_queries_old")
            .execute(&pool)
            .await;
    }

    create_table_schema(
        &pool,
        "saved_queries",
        "CREATE TABLE IF NOT EXISTS saved_queries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            query TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Migration: Check if saved_functions has database_name column
    let sf_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='saved_functions'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or_default()
    .unwrap_or_default();

    if !sf_sql.contains("database_name") {
        println!("Migrating saved_functions schema (adding database_name)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_functions_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_functions RENAME TO saved_functions_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_functions",
            "CREATE TABLE IF NOT EXISTS saved_functions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                function_body TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_functions (id, name, function_body, connection_id, created_at)
             SELECT id, name, function_body, connection_id, created_at FROM saved_functions_old",
        )
        .execute(&pool)
        .await;

        let _ = sqlx::query("DROP TABLE saved_functions_old")
            .execute(&pool)
            .await;
    } else if sf_sql.contains("connections_old") {
        println!("Migrating saved_functions schema (fixing stale foreign key)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_functions_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_functions RENAME TO saved_functions_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_functions",
            "CREATE TABLE IF NOT EXISTS saved_functions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                function_body TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_functions (id, name, function_body, connection_id, database_name, created_at)
             SELECT id, name, function_body, connection_id, database_name, created_at FROM saved_functions_old"
        ).execute(&pool).await;

        let _ = sqlx::query("DROP TABLE saved_functions_old")
            .execute(&pool)
            .await;
    }

    create_table_schema(
        &pool,
        "saved_functions",
        "CREATE TABLE IF NOT EXISTS saved_functions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            function_body TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Create table_filters table to store filter configurations per table
    create_table_schema(
        &pool,
        "table_filters",
        "CREATE TABLE IF NOT EXISTS table_filters (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            connection_id INTEGER NOT NULL,
            database_name TEXT NOT NULL,
            table_name TEXT NOT NULL,
            filters_json TEXT NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
            UNIQUE(connection_id, database_name, table_name)
        );",
    )
    .await?;

    create_table_schema(
        &pool,
        "app_events",
        "CREATE TABLE IF NOT EXISTS app_events (
            id TEXT PRIMARY KEY,
            timestamp DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            correlation_id TEXT NOT NULL,
            level TEXT NOT NULL,
            event TEXT NOT NULL,
            component TEXT NOT NULL,
            outcome TEXT NOT NULL,
            duration_ms INTEGER,
            rows_affected INTEGER,
            error_code TEXT
        );",
    )
    .await?;
    sqlx::query("DELETE FROM app_events WHERE timestamp < datetime('now', '-7 days')")
        .execute(&pool)
        .await
        .map_err(|_| "Failed to expire application events".to_string())?;

    // Legacy releases stored complete connection URLs in SQLite. After migrating
    // that column away, compact the file so deleted pages cannot retain passwords.
    if needs_migration {
        sqlx::query("VACUUM")
            .execute(&pool)
            .await
            .map_err(|e| format!("Failed to securely finalize credential migration: {}", e))?;
    }

    Ok(pool)
}

async fn create_table_schema(
    pool: &Pool<Sqlite>,
    table_name: &str,
    schema_sql: &str,
) -> Result<(), String> {
    sqlx::query(schema_sql)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to create {} table: {}", table_name, e))?;
    Ok(())
}

/// Parse a legacy connection string to extract components
/// Returns (db_type, host, port, database_name)
fn parse_connection_string(conn_str: &str) -> (String, String, i32, Option<String>) {
    // Format: protocol://[user:pass@]host:port[/database]
    let mut db_type = "mysql".to_string();
    let mut host = "localhost".to_string();
    let mut port = 3306;
    let mut database_name = None;

    // Extract protocol
    if let Some(idx) = conn_str.find("://") {
        let protocol = &conn_str[..idx];
        db_type = match protocol {
            "mysql" => "mysql".to_string(),
            "postgres" | "postgresql" => "postgres".to_string(),
            "sqlite" => "sqlite".to_string(),
            _ => protocol.to_string(),
        };

        // Set default port based on db type
        port = match db_type.as_str() {
            "postgres" => 5432,
            "mysql" => 3306,
            _ => 3306,
        };

        let rest = &conn_str[idx + 3..];

        // For SQLite, the rest is the file path
        if db_type == "sqlite" {
            host = rest.to_string();
            return (db_type, host, 0, None);
        }

        // Remove credentials if present (user:pass@)
        let after_creds = if let Some(at_idx) = rest.rfind('@') {
            &rest[at_idx + 1..]
        } else {
            rest
        };

        // Split on / to get host:port and database
        let parts: Vec<&str> = after_creds.splitn(2, '/').collect();
        let host_port = parts[0];

        if parts.len() > 1 {
            // Remove query params from database name
            let db = parts[1].split('?').next().unwrap_or("");
            if !db.is_empty() {
                database_name = Some(db.to_string());
            }
        }

        // Split host:port
        if let Some(colon_idx) = host_port.rfind(':') {
            host = host_port[..colon_idx].to_string();
            if let Ok(p) = host_port[colon_idx + 1..].parse::<i32>() {
                port = p;
            }
        } else {
            host = host_port.to_string();
        }
    }

    (db_type, host, port, database_name)
}
