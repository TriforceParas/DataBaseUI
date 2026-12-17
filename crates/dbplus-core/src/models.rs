use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use zeroize::Zeroizing;

/// New Connection model - stores metadata only, credentials are in OS keyring
#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct Connection {
    pub id: i64,
    pub name: String,
    pub db_type: String, // validated engine ID: mysql/postgres/sqlite/mssql/oracle
    pub host: String,
    pub port: i32,
    pub database_name: Option<String>,
    pub credential_id: Option<String>, // Reference to keyring entry
    pub ssl_mode: Option<String>,
    pub tls_certificate_id: Option<String>,
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<i32>,
    pub ssh_username: Option<String>,
    pub ssh_key_id: Option<String>,
    pub ssh_host_key_policy: Option<String>,
    pub ssh_auth_method: String,
    pub environment: String,
    pub read_only: bool,
    pub connect_timeout_seconds: i32,
    pub query_timeout_seconds: i32,
    pub query_row_limit: i32,
    pub query_result_limit_bytes: i32,
    pub idle_timeout_seconds: i32,
    pub ssh_timeout_seconds: i32,
    pub cloud_provider: Option<String>,
    /// When a session was last opened for this connection (UTC, `YYYY-MM-DD HH:MM:SS`).
    pub last_opened_at: Option<String>,
    pub created_at: String,
}

impl Connection {
    /// The engine of this profile, for dialect decisions in the UI. Profiles are validated when
    /// they are saved or imported, so an unknown id only comes from a store edited by hand; it
    /// reads as SQLite (no dialect extras), and connecting still fails with an error.
    pub fn engine(&self) -> crate::features::engines::Engine {
        crate::features::engines::Engine::from_id(&self.db_type)
            .unwrap_or(crate::features::engines::Engine::Sqlite)
    }
}

/// Credential entry - stored in app DB, actual password in OS keyring
#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct Credential {
    pub id: String,       // UUID
    pub name: String,     // Display name
    pub username: String, // Username (not sensitive)
    pub created_at: String,
}

/// SSH key metadata. Private key contents exist only in the OS keyring.
#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct SshKey {
    pub id: String,
    pub name: String,
    pub public_key_fingerprint: Option<String>,
    pub is_encrypted: bool,
    pub created_at: String,
}

/// TLS material metadata. PEM contents exist only in the OS keyring.
#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct TlsCertificate {
    pub id: String,
    pub name: String,
    pub has_ca_certificate: bool,
    pub has_client_certificate: bool,
    pub has_client_key: bool,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub connection_id: Option<i64>,
    pub database_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct TableTag {
    pub table_name: String,
    pub connection_id: i64,
    pub database_name: String,
    pub tag_id: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ForeignKey {
    pub referenced_table: String,
    pub referenced_column: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ColumnSchema {
    pub name: String,
    pub type_name: String,
    pub is_nullable: bool,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
    pub is_unique: bool,
    pub default_value: Option<String>,
    pub foreign_key: Option<ForeignKey>,
}

#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub struct SavedQuery {
    pub id: i64,
    pub name: String,
    pub query: String,
    pub connection_id: i64,
    pub database_name: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct TlsMaterial {
    pub ca_certificate: Option<Zeroizing<String>>,
    pub client_certificate: Option<Zeroizing<String>>,
    pub client_key: Option<Zeroizing<String>>,
}
