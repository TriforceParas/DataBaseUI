use crate::db::AppState;
use serde::Serialize;

pub async fn close_session(state: &AppState, session_id: String) -> Result<(), String> {
    if !session_id.starts_with("session:") {
        return Err("Invalid session handle".to_string());
    }
    state.sessions.remove_session(&session_id);
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionHealth {
    pub healthy: bool,
    pub latency_ms: Option<u128>,
    pub read_only: bool,
    pub environment: String,
    pub message: String,
}

pub async fn check_session_health(
    state: &AppState,
    session_id: String,
) -> Result<SessionHealth, String> {
    let session = state
        .sessions
        .get_session(&session_id)
        .ok_or_else(|| "Session expired or invalid".to_string())?;

    if let Some(tunnel) = &session.tunnel {
        let mut child = tunnel.lock().await;
        if child
            .try_wait()
            .map_err(|_| "Failed to inspect the SSH tunnel".to_string())?
            .is_some()
        {
            return Ok(SessionHealth {
                healthy: false,
                latency_ms: None,
                read_only: session.read_only,
                environment: session.environment,
                message: "SSH tunnel disconnected".into(),
            });
        }
    }

    match session.pool.ping(5).await {
        Ok(latency_ms) => Ok(SessionHealth {
            healthy: true,
            latency_ms: Some(latency_ms),
            read_only: session.read_only,
            environment: session.environment,
            message: "Connected".into(),
        }),
        Err(message) => Ok(SessionHealth {
            healthy: false,
            latency_ms: None,
            read_only: session.read_only,
            environment: session.environment,
            message,
        }),
    }
}
