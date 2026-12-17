//! Connection profiles: the stored profiles and their vault links (`store`), field
//! validation (`validation`), profile export and import (`profiles`), the connection test
//! (`diagnostics`), and opening pools and sessions (`pool`).

use crate::db::{AppState, NewSession, PoolWrapper, SessionId};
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

mod diagnostics;
mod pool;
mod profiles;
mod store;
mod validation;

pub use diagnostics::*;
pub use pool::*;
pub use profiles::*;
pub use store::*;
pub use validation::*;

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
