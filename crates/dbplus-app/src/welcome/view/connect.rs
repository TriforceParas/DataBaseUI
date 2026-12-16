//! Deleting a connection, and connecting: Continue (restoring tabs), Start fresh, confirmations.

use super::*;

impl WelcomeScreen {
    pub(super) fn delete(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = self.connections.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        let confirmed = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Delete connection?",
                format!(
                    "“{}” will be removed from DB+. Its vault credentials, SSH keys, and TLS profiles are kept.",
                    connection.name
                ),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            match backend
                .call(move |state| async move {
                    dbplus_core::ops::connection::delete_connection(&state, id).await
                })
                .await
            {
                Ok(()) => {
                    let _ = this.update(cx, |_, cx| {
                        update_settings(cx, |prefs| prefs.forget_workspace(id));
                        ConnectionStore::refresh(cx);
                    });
                }
                Err(message) => {
                    let message = if message.message().is_empty() {
                        "The connection could not be deleted.".to_string()
                    } else {
                        message.into_message()
                    };
                    let _ = this.update(cx, |this, cx| this.set_error(Some(message), cx));
                }
            }
        })
        .detach();
    }

    /// Continue: reopen last time's tabs.
    pub(super) fn continue_with(
        &mut self,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.remembered.is_empty() {
            update_settings(cx, |prefs| prefs.request_tab_restore(connection.id));
        }
        self.connect(connection, window, cx);
    }

    /// Open without restoring tabs (Start fresh, or any connection from the list).
    pub(super) fn open_fresh(
        &mut self,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        update_settings(cx, |prefs| prefs.take_tab_restore_request(connection.id));
        self.connect(connection, window, cx);
    }

    /// Starts the connect flow for a saved connection by id (switching from a workspace).
    pub fn start_connect(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(connection) = self.connections.iter().find(|c| c.id == id).cloned() {
            self.connect(connection, window, cx);
        }
    }

    fn connect(&mut self, connection: Connection, window: &mut Window, cx: &mut Context<Self>) {
        if self.connecting || self.connect_pending {
            return;
        }
        self.connect_pending = true;
        self.error = None;
        let production_writable = connection.environment == "production" && !connection.read_only;
        let confirmed = production_writable.then(|| {
            dialogs::typed_confirm(
                window,
                cx,
                DialogOptions::new(
                    "Open a writable production connection?",
                    format!(
                        "Production writes are enabled for {}. Changes you make will affect live data.",
                        connection.name
                    ),
                )
                .confirm_label("Open connection")
                .danger(),
                connection.name.clone(),
            )
        });
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(confirmed) = confirmed {
                if !confirmed.await {
                    let _ = this.update(cx, |this, cx| {
                        this.connect_pending = false;
                        update_settings(cx, |prefs| prefs.take_tab_restore_request(connection.id));
                        this.error = Some("Production connection cancelled. The connection name must match exactly.".into());
                        cx.notify();
                    });
                    return;
                }
            }
            // A credential is required but missing (except for SQLite): ask for it first.
            if connection.engine() != Engine::Sqlite && connection.credential_id.is_none() {
                let _ = this.update(cx, |this, cx| {
                    this.connect_pending = false;
                    cx.emit(WelcomeEvent::PromptCredential { id: connection.id, name: connection.name.clone() })
                });
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.connecting = true;
                loader::set(window, cx, Some(LoaderSpec::new("Connecting to database...")));
                cx.notify();
            });
            let id = connection.id;
            let result = backend
                .call(move |state| async move { dbplus_core::ops::connection::verify_connection_by_id(&state, id).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.connecting = false;
                this.connect_pending = false;
                loader::set(window, cx, None);
                match result {
                    Ok(()) => cx.emit(WelcomeEvent::Connect(Box::new(connection))),
                    Err(message) => {
                        update_settings(cx, |prefs| prefs.take_tab_restore_request(connection.id));
                        this.error = Some(if message.message().is_empty() { "Failed to connect.".into() } else { message.into_message() });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
