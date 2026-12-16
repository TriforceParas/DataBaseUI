//! Opaque backend sessions: the UI only ever holds a `session:<uuid>` handle.

use super::*;
use crate::CoreResult;
use crate::{CoreError, ErrorKind};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::RwLock;
use tokio::process::Child;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct Session {
    pub connection_id: i64,
    pub database_name: Option<String>,
    pub pool: PoolWrapper,
    /// Keeps an SSH forwarding process alive for the lifetime of this session.
    pub tunnel: Option<Arc<Mutex<Child>>>,
    pub read_only: bool,
    pub query_timeout_seconds: u64,
    pub query_row_limit: usize,
    pub query_result_limit_bytes: usize,
    pub environment: String,
    /// Behind a transaction-mode pooler (Supabase 6543, Neon `-pooler`): a backend is shared
    /// between clients, so a running statement cannot be cancelled by backend id.
    pub transaction_pooler: bool,
}

/// A session handle: `session:` followed by a UUID. Parsing is strict, so a malformed or tampered
/// handle is rejected before any lookup. The string form is what crosses into the UI layer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    const PREFIX: &'static str = "session:";

    pub fn generate() -> Self {
        Self(format!("{}{}", Self::PREFIX, uuid::Uuid::new_v4()))
    }

    pub fn parse(value: &str) -> CoreResult<Self> {
        value
            .strip_prefix(Self::PREFIX)
            .filter(|rest| uuid::Uuid::parse_str(rest).is_ok())
            .map(|_| Self(value.to_string()))
            .ok_or_else(|| CoreError::invalid("Invalid session handle"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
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
    /// Behind a transaction-mode pooler (Supabase 6543, Neon `-pooler`): a backend is shared
    /// between clients, so a running statement cannot be cancelled by backend id.
    pub transaction_pooler: bool,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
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
            transaction_pooler,
        } = config;
        let id = SessionId::generate().to_string();
        let session = Session {
            connection_id,
            database_name,
            pool,
            tunnel,
            read_only,
            query_timeout_seconds,
            query_row_limit,
            query_result_limit_bytes,
            environment,
            transaction_pooler,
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

    pub fn remove_session(&self, id: &str) {
        self.sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
    }
}

pub async fn get_connection(state: &AppState, connection_string: &str) -> CoreResult<PoolWrapper> {
    if SessionId::parse(connection_string).is_ok() {
        if let Some(session) = state.sessions.get_session(connection_string) {
            return Ok(session.pool);
        }
        return Err(CoreError::not_found("Session expired or invalid"));
    }
    Err(CoreError::new(
        ErrorKind::Connection,
        "Raw database connection strings are not accepted; an active session is required"
            .to_string(),
    ))
}

pub async fn get_write_connection(state: &AppState, session_id: &str) -> CoreResult<PoolWrapper> {
    let session = state
        .sessions
        .get_session(session_id)
        .ok_or_else(|| CoreError::not_found("Session expired or invalid"))?;
    if session.read_only {
        return Err(CoreError::blocked(
            "This connection is read-only; write operations are blocked by DB+",
        ));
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
    pub transaction_pooler: bool,
}

pub fn get_session_policy(state: &AppState, session_id: &str) -> CoreResult<SessionPolicy> {
    let session = state
        .sessions
        .get_session(session_id)
        .ok_or_else(|| CoreError::not_found("Session expired or invalid"))?;
    Ok(SessionPolicy {
        read_only: session.read_only,
        environment: session.environment,
        query_timeout_seconds: session.query_timeout_seconds,
        query_row_limit: session.query_row_limit,
        query_result_limit_bytes: session.query_result_limit_bytes,
        transaction_pooler: session.transaction_pooler,
    })
}

#[cfg(test)]
mod session_id_tests {
    use super::SessionId;

    #[test]
    fn generated_ids_parse_and_round_trip() {
        let id = SessionId::generate();
        assert_eq!(SessionId::parse(id.as_str()).unwrap(), id);
        assert!(id.to_string().starts_with("session:"));
    }

    #[test]
    fn malformed_handles_are_rejected() {
        for bad in [
            "",
            "session:",
            "session:not-a-uuid",
            "Session:8f14e45f-ceea-467a-9575-1d3ad1b9b1de",
            "postgres://user@host/db",
            " session:8f14e45f-ceea-467a-9575-1d3ad1b9b1de",
        ] {
            assert!(SessionId::parse(bad).is_err(), "{bad:?}");
        }
    }
}
