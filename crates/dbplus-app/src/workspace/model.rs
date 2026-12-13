//! Session policy shared with the React `useSession` hook (no UI, no I/O).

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
    connection.credential_id.is_some() || connection.db_type == "sqlite"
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

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(db_type: &str, credential: Option<&str>) -> Connection {
        Connection {
            id: 1,
            name: "c".into(),
            db_type: db_type.into(),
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

    #[test]
    fn only_silent_connections_reconnect() {
        assert!(can_reconnect(&connection("postgres", Some("c"))));
        assert!(can_reconnect(&connection("sqlite", None)));
        assert!(!can_reconnect(&connection("postgres", None)));
    }

    #[test]
    fn health_carries_the_profile_flags() {
        let mut c = connection("mysql", None);
        c.read_only = true;
        c.environment = "production".into();
        let h = failed(&c, "down".into());
        assert!(!h.healthy && h.read_only && h.environment == "production" && h.message == "down");
        assert!(connected(&c).healthy);
    }
}
