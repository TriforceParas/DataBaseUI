//! The workspace's database session: creates it, pings it every 30 s, and re-creates it with
//! bounded backoff when the check fails and the app can authenticate silently. The session is
//! closed when the window goes away.

use dbplus_core::db::SessionId;
use std::time::Duration;

use dbplus_core::models::Connection;
use dbplus_core::ops::session::SessionHealth;
use gpui_kit::*;

use super::model::{self, HEALTH_INTERVAL, RETRY_DELAYS_MS};
use crate::services::Services;

pub struct WorkspaceSession {
    connection: Connection,
    /// Key under which manual credentials were handed over (used for the first session only).
    handoff_key: String,
    session_id: Option<SessionId>,
    loading: bool,
    reconnecting: bool,
    error: Option<String>,
    health: Option<SessionHealth>,
    /// Bumped whenever the session is replaced so stale work is ignored.
    generation: u64,
    _monitor: Option<Task<()>>,
}

pub enum SessionEvent {
    /// A (new) session id is usable; consumers refetch their data.
    Changed,
}

impl EventEmitter<SessionEvent> for WorkspaceSession {}

impl WorkspaceSession {
    pub fn new(connection: Connection, handoff_key: String) -> Self {
        Self {
            connection,
            handoff_key,
            session_id: None,
            loading: false,
            reconnecting: false,
            error: None,
            health: None,
            generation: 0,
            _monitor: None,
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn session_id(&self) -> Option<&SessionId> {
        self.session_id.as_ref()
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn is_reconnecting(&self) -> bool {
        self.reconnecting
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn health(&self) -> Option<&SessionHealth> {
        self.health.as_ref()
    }

    /// Opens the first session, or replaces the current one (database switch).
    pub fn start(&mut self, database: Option<String>, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.close_current(cx);
        self.health = None;
        self.error = None;
        self.loading = true;
        if let Some(database) = &database {
            self.connection.database_name = Some(database.clone());
        }
        let backend = cx.global::<Services>().backend.clone();
        let (id, key) = (self.connection.id, self.handoff_key.clone());
        let database = self
            .connection
            .database_name
            .clone()
            .filter(|d| !d.is_empty());
        let task = backend.call(move |s| async move {
            dbplus_core::ops::session::create_session(&s, Some(&key), id, database).await
        });
        cx.notify();
        self._monitor = Some(cx.spawn(async move |this, cx| {
            let created = task.await;
            let proceed = this
                .update(cx, |this, cx| {
                    if this.generation != generation {
                        if let Ok(stale) = &created {
                            this.close_remote(stale.clone(), cx);
                        }
                        return false;
                    }
                    this.loading = false;
                    match &created {
                        Ok(session) => {
                            this.session_id = Some(session.clone());
                            this.health = Some(model::connected(&this.connection));
                            cx.emit(SessionEvent::Changed);
                        }
                        Err(error) => this.error = Some(error.to_string()),
                    }
                    cx.notify();
                    created.is_ok()
                })
                .unwrap_or(false);
            if proceed {
                Self::monitor(this, generation, cx).await;
            }
        }));
    }

    async fn monitor(this: WeakEntity<Self>, generation: u64, cx: &mut AsyncApp) {
        loop {
            let Ok(Some((backend, session))) = this.update(cx, |this, cx| {
                (this.generation == generation)
                    .then(|| this.session_id.clone())
                    .flatten()
                    .map(|s| (cx.global::<Services>().backend.clone(), s))
            }) else {
                return;
            };
            let result = backend
                .call(move |s| async move {
                    dbplus_core::ops::session::check_session_health(&s, session).await
                })
                .await;
            let healthy = this
                .update(cx, |this, cx| {
                    if this.generation != generation {
                        return true;
                    }
                    let health = result
                        .unwrap_or_else(|e| model::failed(&this.connection, e.into_message()));
                    let ok = health.healthy;
                    this.health = Some(health);
                    cx.notify();
                    ok
                })
                .unwrap_or(true);
            if !healthy && !Self::reconnect(&this, generation, cx).await {
                // Gave up or was replaced: keep pinging so the indicator can recover.
            }
            cx.background_executor().timer(HEALTH_INTERVAL).await;
        }
    }

    /// Returns true when a replacement session is in place.
    async fn reconnect(this: &WeakEntity<Self>, generation: u64, cx: &mut AsyncApp) -> bool {
        let Ok(Some(connection)) = this.update(cx, |this, _| {
            (this.generation == generation
                && model::can_reconnect(&this.connection)
                && !this.reconnecting)
                .then(|| this.connection.clone())
        }) else {
            return false;
        };
        let _ = this.update(cx, |this, cx| {
            this.reconnecting = true;
            cx.notify();
        });
        let mut done = false;
        for delay in RETRY_DELAYS_MS {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let Ok(backend) = this.update(cx, |this, cx| {
                (this.generation == generation).then(|| cx.global::<Services>().backend.clone())
            }) else {
                break;
            };
            let Some(backend) = backend else { break };
            let (id, database) = (
                connection.id,
                connection.database_name.clone().filter(|d| !d.is_empty()),
            );
            let created = backend
                .call(move |s| async move {
                    dbplus_core::ops::session::create_session(&s, None, id, database).await
                })
                .await;
            let replaced = this
                .update(cx, |this, cx| {
                    if this.generation != generation {
                        if let Ok(stale) = &created {
                            this.close_remote(stale.clone(), cx);
                        }
                        return Some(false);
                    }
                    match created {
                        Ok(session) => {
                            if let Some(previous) = this.session_id.replace(session) {
                                this.close_remote(previous, cx);
                            }
                            this.error = None;
                            this.health = Some(model::connected(&this.connection));
                            cx.emit(SessionEvent::Changed);
                            cx.notify();
                            Some(true)
                        }
                        Err(error) => {
                            this.error = Some(error.into_message());
                            cx.notify();
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            if let Some(ok) = replaced {
                done = ok;
                break;
            }
        }
        let _ = this.update(cx, |this, cx| {
            this.reconnecting = false;
            cx.notify();
        });
        done
    }

    fn close_remote(&self, session: SessionId, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        backend.spawn_detached({
            let state = backend.state().clone();
            async move {
                let _ = dbplus_core::ops::session::close_session(&state, session).await;
            }
        });
    }

    fn close_current(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.session_id.take() {
            self.close_remote(session, cx);
        }
    }

    /// Closes the session (window closing).
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self._monitor = None;
        self.close_current(cx);
    }
}
