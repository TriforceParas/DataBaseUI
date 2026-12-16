//! Shared application state: app store pool, sessions, and short-lived window data.

use crate::CoreError;
use crate::CoreResult;
use sqlx::{Pool, Sqlite};

use super::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::RwLock;
use zeroize::Zeroizing;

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

    pub fn start_cancellable_operation(&self, id: &str) -> CoreResult<Arc<AtomicBool>> {
        uuid::Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid operation ID"))?;
        let mut operations = self
            .cancellable_operations
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        operations.retain(|_, (_, created)| created.elapsed().as_secs() < 15 * 60);
        if operations.len() >= 64 || operations.contains_key(id) {
            return Err(CoreError::invalid(
                "Too many active operations or duplicate operation ID",
            ));
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        operations.insert(
            id.to_string(),
            (cancelled.clone(), std::time::Instant::now()),
        );
        Ok(cancelled)
    }

    pub fn cancel_operation(&self, id: &str) -> CoreResult<bool> {
        uuid::Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid operation ID"))?;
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
