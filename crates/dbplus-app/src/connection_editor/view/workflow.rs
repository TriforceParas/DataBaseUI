//! Pasting a connection URL, browsing for a SQLite file, Test Connection and Save.

use super::*;

impl ConnectionEditor {
    pub(super) fn apply_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.url_text.trim().is_empty() {
            return;
        }
        let notice = self.form.apply_url(&self.url_text);
        let ok = !notice.error;
        self.url_notice = Some(notice);
        if ok {
            // The string (and any password in it) is dropped as soon as it is applied.
            self.url_text.clear();
            self.url
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
            self.after_bulk_change(window, cx);
        }
        cx.notify();
    }

    pub(super) fn browse_sqlite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.form.host = path.to_string_lossy().into_owned();
                this.after_bulk_change(window, cx);
            });
        })
        .detach();
    }

    /// "Test & diagnose": runs the staged diagnostics, or cancels a running one.
    pub fn test_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        if let Some(id) = self.testing.clone() {
            // Detached on purpose: dropping a `BackendTask` would abort the cancel itself.
            let state = backend.state().clone();
            backend.spawn_detached(async move {
                let _ = dbplus_core::ops::connection::cancel_connection_diagnostics(&state, id);
            });
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.testing = Some(id.clone());
        self.test_success = None;
        self.diagnostics.clear();
        let p = self.form.payload();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::connection::diagnose_connection_config(
                &s,
                id,
                p.db_type,
                p.host,
                p.port,
                p.database_name,
                p.credential_id,
                p.ssl_mode,
                p.tls_certificate_id,
                p.ssh_enabled,
                p.ssh_host,
                p.ssh_port,
                p.ssh_username,
                p.ssh_key_id,
                p.ssh_host_key_policy,
                p.ssh_auth_method,
                p.environment,
                p.read_only,
                p.connect_timeout_seconds,
                p.query_timeout_seconds,
                p.query_row_limit,
                p.query_result_limit_bytes,
                p.idle_timeout_seconds,
                p.ssh_timeout_seconds,
                p.cloud_provider,
            )
            .await
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.testing = None;
                match result {
                    Ok(stages) => {
                        this.test_success = Some(!stages.iter().any(|s| s.status == "failed"));
                        this.diagnostics = stages;
                    }
                    Err(message) => {
                        this.test_success = Some(false);
                        let message = if message.message().is_empty() {
                            "Unable to run connection diagnostics".to_string()
                        } else {
                            message.into_message()
                        };
                        cx.emit(EditorEvent::ShowError {
                            title: "Diagnostics Failed".into(),
                            message,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Validates, confirms a writable production profile, then saves or updates.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.save_pending {
            return;
        }
        if let Err(error) = self.form.validate() {
            cx.emit(EditorEvent::ShowError {
                title: error.title.into(),
                message: error.message.into(),
            });
            return;
        }
        let name = self.form.trimmed_name().to_string();
        let confirm = self.form.needs_production_confirmation().then(|| {
            dialogs::typed_confirm(
                window,
                cx,
                DialogOptions::new(
                    "Save a writable production profile?",
                    "This profile permits writes to a production database.",
                )
                .confirm_label("Save profile")
                .danger(),
                name.clone(),
            )
        });
        let backend = cx.global::<Services>().backend.clone();
        let id = self.connection_id;
        let p = self.form.payload();
        // Set now, not in the task: a second click before the task starts would save twice.
        self.save_pending = true;
        cx.spawn_in(window, async move |this, cx| {
            if let Some(confirm) = confirm {
                if !confirm.await {
                    let _ = this.update(cx, |this, cx| {
                        this.save_pending = false;
                        cx.emit(EditorEvent::ShowError {
                            title: "Production Write Guard".into(),
                            message: "Connection name did not match. The writable production profile was not saved.".into(),
                        })
                    });
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.saving = true;
                cx.notify();
            });
            let result = backend
                .call(move |s| async move {
                    match id {
                        Some(id) => dbplus_core::ops::connection::update_connection(
                            &s, id, name, p.db_type, p.host, p.port, p.database_name, p.credential_id, p.ssl_mode,
                            p.tls_certificate_id, p.ssh_enabled, p.ssh_host, p.ssh_port, p.ssh_username, p.ssh_key_id,
                            p.ssh_host_key_policy, p.ssh_auth_method, p.environment, p.read_only,
                            p.connect_timeout_seconds, p.query_timeout_seconds, p.query_row_limit,
                            p.query_result_limit_bytes, p.idle_timeout_seconds, p.ssh_timeout_seconds, p.cloud_provider,
                        )
                        .await,
                        None => dbplus_core::ops::connection::save_connection(
                            &s, name, p.db_type, p.host, p.port, p.database_name, p.credential_id, p.ssl_mode,
                            p.tls_certificate_id, p.ssh_enabled, p.ssh_host, p.ssh_port, p.ssh_username, p.ssh_key_id,
                            p.ssh_host_key_policy, p.ssh_auth_method, p.environment, p.read_only,
                            p.connect_timeout_seconds, p.query_timeout_seconds, p.query_row_limit,
                            p.query_result_limit_bytes, p.idle_timeout_seconds, p.ssh_timeout_seconds, p.cloud_provider,
                        )
                        .await
                        .map(|_| ()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                this.save_pending = false;
                match result {
                    Ok(()) => cx.emit(EditorEvent::Close),
                    Err(message) => cx.emit(EditorEvent::ShowError {
                        title: "Save Failed".into(),
                        message: if message.message().is_empty() { "Failed to save connection".into() } else { message.into_message() },
                    }),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
