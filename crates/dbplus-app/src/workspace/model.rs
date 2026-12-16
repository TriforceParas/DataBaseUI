//! Session policy of a workspace (no UI, no I/O).

use dbplus_core::features::engines::Engine;
use dbplus_core::models::Connection;
use dbplus_core::ops::session::SessionHealth;
use std::time::Duration;

/// Waits before each reconnect attempt after a failed health check.
pub const RETRY_DELAYS_MS: [u64; 3] = [500, 1500, 4000];
/// How often the session is pinged.
pub const HEALTH_INTERVAL: Duration = Duration::from_secs(30);

/// A dropped session is only re-created when the app can authenticate again without asking:
/// a vault credential, or SQLite (no credentials).
pub fn can_reconnect(connection: &Connection) -> bool {
    connection.credential_id.is_some() || connection.engine() == Engine::Sqlite
}

/// Health shown right after a session was created.
pub fn connected(connection: &Connection) -> SessionHealth {
    SessionHealth {
        healthy: true,
        latency_ms: None,
        read_only: connection.read_only,
        environment: connection.environment.clone(),
        message: "Connected".into(),
    }
}

/// Health shown when the check itself failed.
pub fn failed(connection: &Connection, message: String) -> SessionHealth {
    SessionHealth {
        healthy: false,
        latency_ms: None,
        read_only: connection.read_only,
        environment: connection.environment.clone(),
        message,
    }
}

/// A fully populated connection for tests.
#[cfg(test)]
pub(crate) fn test_connection(engine: Engine, credential: Option<&str>) -> Connection {
    Connection {
        id: 1,
        name: "c".into(),
        db_type: engine.id().into(),
        host: "h".into(),
        port: 1,
        database_name: None,
        credential_id: credential.map(str::to_string),
        ssl_mode: None,
        tls_certificate_id: None,
        ssh_enabled: false,
        ssh_host: None,
        ssh_port: None,
        ssh_username: None,
        ssh_key_id: None,
        ssh_host_key_policy: None,
        ssh_auth_method: "key".into(),
        environment: "development".into(),
        read_only: false,
        connect_timeout_seconds: 10,
        query_timeout_seconds: 30,
        query_row_limit: 1000,
        query_result_limit_bytes: 0,
        idle_timeout_seconds: 0,
        ssh_timeout_seconds: 10,
        cloud_provider: None,
        last_opened_at: None,
        created_at: String::new(),
    }
}

/// The kind of write an action performs, for the write guard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Write {
    Grid,
    Schema,
}

/// `None` when the write may go ahead; otherwise the toast (title, message) explaining why not.
pub fn write_guard(connection: &Connection, write: Write) -> Option<(&'static str, &'static str)> {
    use dbplus_core::features::engines::{Capability, Engine};
    let capability = match write {
        Write::Grid => Capability::GridWrite,
        Write::Schema => Capability::SchemaWrite,
    };
    let supported = Engine::from_id(&connection.db_type).is_some_and(|e| e.supports(capability));
    if connection.read_only {
        Some((
            "Read-only connection",
            "DB+ blocked this write before it reached the database.",
        ))
    } else if !supported {
        Some((
            "Action unavailable",
            match write {
                Write::Schema => "Schema changes are not yet supported for this database engine. You can still browse data and use the SQL editor.",
                Write::Grid => "Grid editing are not yet supported for this database engine. You can still browse data and use the SQL editor.",
            },
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::test_connection as connection;

    #[test]
    fn only_silent_connections_reconnect() {
        assert!(can_reconnect(&connection(Engine::Postgres, Some("c"))));
        assert!(can_reconnect(&connection(Engine::Sqlite, None)));
        assert!(!can_reconnect(&connection(Engine::Postgres, None)));
    }

    #[test]
    fn health_carries_the_profile_flags() {
        let mut c = connection(Engine::Mysql, None);
        c.read_only = true;
        c.environment = "production".into();
        let h = failed(&c, "down".into());
        assert!(!h.healthy && h.read_only && h.environment == "production" && h.message == "down");
        assert!(connected(&c).healthy);
    }

    #[test]
    fn writes_are_guarded_by_read_only_and_engine_support() {
        let mut c = test_connection(Engine::Mysql, None);
        assert_eq!(write_guard(&c, Write::Grid), None);
        c.read_only = true;
        assert_eq!(
            write_guard(&c, Write::Schema).unwrap().0,
            "Read-only connection"
        );
        let mssql = test_connection(Engine::Mssql, None);
        let (title, message) = write_guard(&mssql, Write::Grid).expect("mssql grid writes are off");
        assert_eq!(title, "Action unavailable");
        assert!(message.starts_with("Grid editing"));
    }
}
