//! `PoolWrapper`: one connection handle per database engine, plus the shared execute helpers.

use crate::features::engines::Engine;
use crate::models::TlsMaterial;
use crate::{CoreError, CoreResult, ErrorKind};
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlPoolOptions},
    postgres::{PgConnectOptions, PgPoolOptions},
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    MySql, Pool, Postgres, Sqlite,
};
use std::str::FromStr;
use std::time::Duration;

use std::sync::Arc;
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

/// Opens and closes one connection before the pool is built. A pool retries failed connects
/// until its acquire timeout and then reports only "pool timed out"; a direct connection fails
/// at once with the real cause (connection refused, wrong password, unknown database).
async fn probe<O>(options: &O, timeout: Duration, label: &str) -> CoreResult<()>
where
    O: sqlx::ConnectOptions,
    O::Connection: Sized,
{
    let connection = tokio::time::timeout(timeout, options.connect())
        .await
        .map_err(|_| {
            CoreError::timeout(format!(
                "{label} connection timed out after {} seconds",
                timeout.as_secs()
            ))
        })?
        .map_err(|error| CoreError::from(error).context(format!("{label} connection failed")))?;
    let _ = sqlx::Connection::close(connection).await;
    Ok(())
}

/// Whether a failed connect is worth another attempt: not when the server answered and refused
/// (login, unknown database), and not after a full timeout.
pub fn worth_retrying(error: &CoreError) -> bool {
    use crate::ErrorKind;
    let answered = matches!(
        error.kind(),
        ErrorKind::Database
            | ErrorKind::ForeignKey
            | ErrorKind::Unique
            | ErrorKind::Constraint
            | ErrorKind::Timeout
            | ErrorKind::InvalidInput
    );
    let message = error.message();
    !answered
        && !message.contains("error returned from database")
        && !message.contains("timed out after")
}

impl PoolWrapper {
    pub fn engine(&self) -> Engine {
        match self {
            PoolWrapper::Mysql(_) => Engine::Mysql,
            PoolWrapper::Postgres(_) => Engine::Postgres,
            PoolWrapper::Sqlite(_) => Engine::Sqlite,
            PoolWrapper::Mssql(_) => Engine::Mssql,
            PoolWrapper::Oracle(_) => Engine::Oracle,
        }
    }

    pub fn engine_name(&self) -> &'static str {
        match self {
            PoolWrapper::Mysql(_) => "mysql",
            PoolWrapper::Postgres(_) => "postgres",
            PoolWrapper::Sqlite(_) => "sqlite",
            PoolWrapper::Mssql(_) => "mssql",
            PoolWrapper::Oracle(_) => "oracle",
        }
    }

    /// Runs one statement with positional arguments and returns the affected row count.
    /// Supported for the sqlx engines (MySQL, Postgres, SQLite).
    pub async fn execute(&self, sql: &str, args: &[Option<String>]) -> CoreResult<u64> {
        macro_rules! run {
            ($pool:expr) => {{
                let mut query = sqlx::query(crate::db::dynamic_sql(sql));
                for arg in args {
                    query = query.bind(arg.clone());
                }
                query
                    .execute($pool)
                    .await
                    .map(|result| result.rows_affected())
                    .map_err(CoreError::from)
            }};
        }
        match self {
            PoolWrapper::Mysql(p) => run!(p),
            PoolWrapper::Postgres(p) => run!(p),
            PoolWrapper::Sqlite(p) => run!(p),
            PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
                Err(CoreError::not_supported(format!(
                    "This operation is not available for {} connections yet",
                    self.engine_name()
                )))
            }
        }
    }

    /// Runs statements in order. Postgres and SQLite run them in one transaction; MySQL DDL
    /// commits implicitly, so there each statement runs on its own.
    pub async fn execute_all(&self, statements: &[String]) -> CoreResult<()> {
        macro_rules! in_transaction {
            ($pool:expr) => {{
                let mut tx = $pool.begin().await.map_err(CoreError::from)?;
                for statement in statements {
                    sqlx::query(crate::db::dynamic_sql(statement))
                        .execute(&mut *tx)
                        .await
                        .map_err(CoreError::from)?;
                }
                tx.commit().await.map_err(CoreError::from)
            }};
        }
        match self {
            PoolWrapper::Postgres(p) => in_transaction!(p),
            PoolWrapper::Sqlite(p) => in_transaction!(p),
            PoolWrapper::Mysql(p) => {
                for statement in statements {
                    sqlx::query(crate::db::dynamic_sql(statement))
                        .execute(p)
                        .await
                        .map_err(CoreError::from)?;
                }
                Ok(())
            }
            PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
                Err(CoreError::not_supported(format!(
                    "This operation is not available for {} connections yet",
                    self.engine_name()
                )))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn new(
        connection_string: Option<&str>,
        engine: Engine,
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
        transaction_pooler: bool,
    ) -> CoreResult<Self> {
        let connect_timeout = Duration::from_secs(connect_timeout_seconds);
        let idle_timeout = Duration::from_secs(idle_timeout_seconds);
        if engine == Engine::Mssql {
            let username = username
                .ok_or_else(|| CoreError::invalid("SQL Server requires a database username"))?;
            let password = password
                .ok_or_else(|| CoreError::invalid("SQL Server requires a database password"))?;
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
            .map_err(|_| {
                CoreError::new(
                    ErrorKind::Connection,
                    "SQL Server network connection failed",
                )
            })?;
            tcp.set_nodelay(true).map_err(|_| {
                CoreError::other("Failed to configure the SQL Server network connection")
            })?;
            let client = tokio::time::timeout(
                connect_timeout,
                tiberius::Client::connect(config, tcp.compat_write()),
            )
            .await
            .map_err(|_| {
                format!("SQL Server login timed out after {connect_timeout_seconds} seconds")
            })?
            .map_err(|_| {
                CoreError::new(
                    ErrorKind::Connection,
                    "SQL Server authentication or TLS negotiation failed",
                )
            })?;
            Ok(PoolWrapper::Mssql(Arc::new(Mutex::new(client))))
        } else if engine == Engine::Oracle {
            let username = username
                .ok_or_else(|| CoreError::invalid("Oracle requires a database username"))?;
            let password = password
                .ok_or_else(|| CoreError::invalid("Oracle requires a database password"))?;
            let service_name = database_name
                .filter(|value| !value.is_empty())
                .ok_or_else(|| CoreError::invalid("Oracle requires a service name"))?;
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
                .map_err(|_| CoreError::other("Oracle connection worker failed"))??;
            Ok(PoolWrapper::Oracle(Arc::new(std::sync::Mutex::new(
                connection,
            ))))
        } else if connection_string.is_some_and(|value| value.starts_with("mysql")) {
            let connection_string = connection_string
                .ok_or_else(|| CoreError::invalid("Missing MySQL connection configuration"))?;
            let mut options = MySqlConnectOptions::from_str(connection_string)
                .map_err(|_| CoreError::invalid("Invalid MySQL connection configuration"))?;
            if let Some(ca) = &tls.ca_certificate {
                options = options.ssl_ca_from_pem(ca.as_bytes().to_vec());
            }
            if let Some(cert) = &tls.client_certificate {
                options = options.ssl_client_cert_from_pem(cert.as_bytes());
            }
            if let Some(key) = &tls.client_key {
                options = options.ssl_client_key_from_pem(key.as_bytes());
            }
            probe(&options, connect_timeout, "MySQL").await?;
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
                .map_err(|error| CoreError::from(error).context("MySQL connection failed"))?;
            Ok(PoolWrapper::Mysql(pool))
        } else if connection_string.is_some_and(|value| value.starts_with("postgres")) {
            let connection_string = connection_string
                .ok_or_else(|| CoreError::invalid("Missing PostgreSQL connection configuration"))?;
            let mut options = PgConnectOptions::from_str(connection_string)
                .map_err(|_| CoreError::invalid("Invalid PostgreSQL connection configuration"))?;
            if let Some(ca) = &tls.ca_certificate {
                options = options.ssl_root_cert_from_pem(ca.as_bytes().to_vec());
            }
            if let Some(cert) = &tls.client_certificate {
                options = options.ssl_client_cert_from_pem(cert.as_bytes());
            }
            if let Some(key) = &tls.client_key {
                options = options.ssl_client_key_from_pem(key.as_bytes());
            }
            if transaction_pooler {
                // Transaction-mode poolers can hand each transaction a different backend, so
                // server-side prepared statements cannot be cached.
                options = options.statement_cache_capacity(0);
            }
            probe(&options, connect_timeout, "PostgreSQL").await?;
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
                .map_err(|error| CoreError::from(error).context("PostgreSQL connection failed"))?;
            Ok(PoolWrapper::Postgres(pool))
        } else {
            let connection_string = connection_string
                .ok_or_else(|| CoreError::invalid("Missing SQLite connection configuration"))?;
            let options = SqliteConnectOptions::from_str(connection_string)
                .map_err(|_| CoreError::invalid("Invalid SQLite connection configuration"))?;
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
                .map_err(|error| CoreError::from(error).context("SQLite connection failed"))?;
            Ok(PoolWrapper::Sqlite(pool))
        }
    }

    pub async fn ping(&self, timeout_seconds: u64) -> CoreResult<u128> {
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
            .map_err(|_| CoreError::timeout("Connection health check timed out"))?
            .map_err(|_| {
                CoreError::new(
                    ErrorKind::Connection,
                    "The database connection is unavailable",
                )
            })?;
        Ok(started.elapsed().as_millis())
    }
}

#[cfg(test)]
mod retry_tests {
    use super::worth_retrying;
    use crate::CoreError;

    #[test]
    fn only_transient_connect_failures_are_retried() {
        assert!(worth_retrying(
            &CoreError::from("MySQL connection failed: error communicating with database: Connection refused (os error 111)")
        ));
        assert!(!worth_retrying(
            &CoreError::from("PostgreSQL connection failed: error returned from database: password authentication failed for user \"postgres\"")
        ));
        assert!(!worth_retrying(&CoreError::from(
            "MySQL connection timed out after 5 seconds"
        )));
    }
}
