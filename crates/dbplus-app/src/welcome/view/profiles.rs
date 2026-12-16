//! Exporting and importing connection profiles (no secrets).

use super::*;

impl WelcomeScreen {
    fn start_directory(&self, cx: &App) -> std::path::PathBuf {
        let saved = Settings::get(cx).default_export_path.clone();
        if !saved.is_empty() {
            return saved.into();
        }
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| ".".into())
    }

    /// Asks where to save, then writes the sanitized profiles there.
    pub fn export_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        let picked = cx.prompt_for_new_path(
            &self.start_directory(cx),
            Some("dbplus-connection-profiles.json"),
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.export_to(path, window, cx));
        })
        .detach();
    }

    /// Writes the sanitized connection profiles (no secrets, no vault IDs) to `path`.
    pub fn export_to(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backend = cx.global::<Services>().backend.clone();
        let count = self.connections.len();
        cx.spawn_in(window, async move |this, cx| {
            let result = backend
                .call(|state| async move {
                    dbplus_core::ops::connection::export_connection_profiles(&state, None).await
                })
                .await
                ;
            let result = match result {
                Ok(content) => {
                    cx.background_spawn(async move {
                        std::fs::write(&path, content)
                            .map_err(|_| "Connection profile export failed.".to_string())
                    })
                    .await
                }
                Err(e) => Err(e.into_message()),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.notice = Some(format!(
                            "Exported {count} sanitized connection profile(s). No secrets or vault IDs were included."
                        ));
                    }
                    Err(message) => this.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a profiles file, then imports it.
    pub fn import_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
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
            let _ = this.update_in(cx, |this, window, cx| this.import_from(path, window, cx));
        })
        .detach();
    }

    /// Imports the profiles in `path`, after asking whether to re-link vault items by name.
    pub fn import_from(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backend = cx.global::<Services>().backend.clone();
        let relink = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Re-link vault items?",
                "Link imported profiles to local credentials, SSH keys, and TLS profiles whose display names match exactly. No secret material is imported.",
            )
            .confirm_label("Re-link matches")
            .cancel_label("Import without linking"),
        );
        // Read off the UI thread, and refuse an oversized file before loading it all into memory.
        let content = cx.background_spawn(async move {
            let limit = dbplus_core::ops::connection::MAX_CONNECTION_PROFILE_IMPORT_BYTES as u64;
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > limit => {
                    return Err(
                        "Connection profile bundle must be between 1 byte and 1 MiB".to_string()
                    )
                }
                Err(_) => return Err("Connection profile import failed.".to_string()),
                Ok(_) => {}
            }
            std::fs::read_to_string(&path)
                .map_err(|_| "Connection profile import failed.".to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let content = content.await;
            let relink = relink.await;
            let result = match content {
                Ok(content) => {
                    backend
                        .call(move |state| async move {
                            dbplus_core::ops::connection::import_connection_profiles(&state, content, relink).await
                        })
                        .await
                }
                Err(message) => Err(dbplus_core::CoreError::from(message)),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(result) => {
                        this.notice = Some(format!(
                            "Imported {} profile(s). {} profile(s) still need a local credential, TLS profile, or SSH key link.",
                            result.imported, result.needs_secret_relink
                        ));
                        ConnectionStore::refresh(cx);
                    }
                    Err(message) => this.error = Some(message.into_message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }
}
