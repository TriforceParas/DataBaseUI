//! The connection editor (port of `ConnectionWindow.tsx`, `SupabaseGuide.tsx` and
//! `ConnectionWindow.module.css`).

use dbplus_core::features::engines::{Capability, Engine};
use dbplus_core::models::{Credential, SshKey, TlsCertificate};
use dbplus_core::ops::connection::DiagnosticStage;
use dbplus_core::services::cloud_postgres::{supabase_guidance, SupabaseEndpoint};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::form::{self, bounded_number, ConnectionForm, Range, UrlNotice, ENGINES, ENVIRONMENTS};
use super::presets;
use crate::dialogs::{self, DialogOptions};
use crate::select::{SelectOption, ThemedSelect};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::form::{button, checkbox_box, field, text_input};
use crate::ui::icon_names::AppIcon;
use crate::ui::{db_icon, icon, r};

/// What the editor asks its window to do.
pub enum EditorEvent {
    Close,
    ShowError { title: String, message: String },
    OpenVault,
}

impl EventEmitter<EditorEvent> for ConnectionEditor {}

type Setter = fn(&mut ConnectionForm, &str);

/// Numeric fields in the order of the budget grid.
#[derive(Clone, Copy)]
enum Number {
    Port,
    SshPort,
    Connect,
    Query,
    Rows,
    ResultMib,
    Idle,
    SshTimeout,
}

impl Number {
    fn range(self) -> Range {
        match self {
            Number::Port | Number::SshPort => form::PORT,
            Number::Connect => form::CONNECT_SECONDS,
            Number::Query => form::QUERY_SECONDS,
            Number::Rows => form::ROW_LIMIT,
            Number::ResultMib => form::RESULT_MIB,
            Number::Idle => form::IDLE_SECONDS,
            Number::SshTimeout => form::SSH_SECONDS,
        }
    }

    fn get(self, f: &ConnectionForm) -> i64 {
        match self {
            Number::Port => f.port,
            Number::SshPort => f.ssh_port,
            Number::Connect => f.connect_timeout_seconds,
            Number::Query => f.query_timeout_seconds,
            Number::Rows => f.query_row_limit,
            Number::ResultMib => f.query_result_limit_mb,
            Number::Idle => f.idle_timeout_seconds,
            Number::SshTimeout => f.ssh_timeout_seconds,
        }
    }

    fn set(self, f: &mut ConnectionForm, value: i64) {
        match self {
            Number::Port => f.port = value,
            Number::SshPort => f.ssh_port = value,
            Number::Connect => f.connect_timeout_seconds = value,
            Number::Query => f.query_timeout_seconds = value,
            Number::Rows => f.query_row_limit = value,
            Number::ResultMib => f.query_result_limit_mb = value,
            Number::Idle => f.idle_timeout_seconds = value,
            Number::SshTimeout => f.ssh_timeout_seconds = value,
        }
    }
}

pub struct ConnectionEditor {
    connection_id: Option<i64>,
    form: ConnectionForm,
    // text inputs
    name: Entity<InputState>,
    host: Entity<InputState>,
    database: Entity<InputState>,
    url: Entity<InputState>,
    ssh_host: Entity<InputState>,
    ssh_user: Entity<InputState>,
    numbers: Vec<(Number, Entity<InputState>)>,
    // selects
    preset: Entity<ThemedSelect>,
    environment: Entity<ThemedSelect>,
    credential: Entity<ThemedSelect>,
    tls_mode: Entity<ThemedSelect>,
    tls_cert: Entity<ThemedSelect>,
    ssh_auth: Entity<ThemedSelect>,
    ssh_key: Entity<ThemedSelect>,
    ssh_policy: Entity<ThemedSelect>,
    // vault lists
    credentials: Vec<Credential>,
    ssh_keys: Vec<SshKey>,
    tls_certificates: Vec<TlsCertificate>,
    // transient state
    url_text: String,
    url_notice: Option<UrlNotice>,
    diagnostics: Vec<DiagnosticStage>,
    testing: Option<String>,
    test_success: Option<bool>,
    saving: bool,
    /// A save was started (its confirm dialog may still be open); blocks a second one.
    save_pending: bool,
    scroll: ScrollHandle,
    /// Counts vault reads so a slow, older read never overwrites a newer one.
    vault_reads: u64,
}

impl ConnectionEditor {
    pub fn new(connection_id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.entity().downgrade();
        let mk = |cx: &mut Context<Self>, window: &mut Window, placeholder: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name = mk(cx, window, "Production reporting (read-only)");
        let host = mk(cx, window, "db.example.com");
        let database = mk(cx, window, "");
        let url = mk(cx, window, "postgresql://user@host:5432/postgres");
        let ssh_host = mk(cx, window, "bastion.example.com");
        let ssh_user = mk(cx, window, "deploy");
        let numbers: Vec<(Number, Entity<InputState>)> = [
            Number::Port,
            Number::SshPort,
            Number::Connect,
            Number::Query,
            Number::Rows,
            Number::ResultMib,
            Number::Idle,
            Number::SshTimeout,
        ]
        .into_iter()
        .map(|n| (n, mk(cx, window, "")))
        .collect();

        // A select that routes its choice to a setter on the form.
        let select =
            |cx: &mut Context<Self>,
             id: &'static str,
             setter: fn(&mut Self, &str, &mut Window, &mut Context<Self>)| {
                let this = this.clone();
                cx.new(|cx| {
                    ThemedSelect::new(
                        id,
                        Vec::new(),
                        "",
                        move |value, window, cx| {
                            let value = value.to_string();
                            let _ =
                                this.update(cx, |editor, cx| setter(editor, &value, window, cx));
                        },
                        cx,
                    )
                })
            };
        let preset = select(cx, "cloud-preset", |e, v, w, cx| {
            e.form.apply_preset(v);
            e.after_bulk_change(w, cx);
        });
        let environment = select(cx, "environment", |e, v, w, cx| {
            e.form.environment = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });
        let credential = select(cx, "credential", |e, v, w, cx| {
            e.form.credential_id = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });
        let tls_mode = select(cx, "tls-mode", |e, v, w, cx| {
            e.form.set_tls_mode(v);
            e.after_bulk_change(w, cx);
        });
        let tls_cert = select(cx, "tls-cert", |e, v, w, cx| {
            e.form.tls_certificate_id = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });
        let ssh_auth = select(cx, "ssh-auth", |e, v, w, cx| {
            e.form.ssh_auth_method = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });
        let ssh_key = select(cx, "ssh-key", |e, v, w, cx| {
            e.form.ssh_key_id = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });
        let ssh_policy = select(cx, "ssh-policy", |e, v, w, cx| {
            e.form.ssh_host_key_policy = v.to_string();
            e.reset_status();
            e.sync_widgets(w, cx);
        });

        let mut editor = Self {
            connection_id,
            form: ConnectionForm::default(),
            name,
            host,
            database,
            url,
            ssh_host,
            ssh_user,
            numbers,
            preset,
            environment,
            credential,
            tls_mode,
            tls_cert,
            ssh_auth,
            ssh_key,
            ssh_policy,
            credentials: Vec::new(),
            ssh_keys: Vec::new(),
            tls_certificates: Vec::new(),
            url_text: String::new(),
            url_notice: None,
            diagnostics: Vec::new(),
            testing: None,
            test_success: None,
            saving: false,
            save_pending: false,
            scroll: ScrollHandle::new(),
            vault_reads: 0,
        };
        editor.bind_inputs(window, cx);
        editor.after_bulk_change(window, cx);
        editor.refresh_vault(window, cx);
        if let Some(id) = connection_id {
            editor.load(id, window, cx);
        }
        editor
    }

    // ----- wiring -----

    fn bind_text(
        &mut self,
        state: &Entity<InputState>,
        setter: Setter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            state,
            window,
            move |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    setter(&mut this.form, &text);
                    this.reset_status();
                    cx.notify();
                }
            },
        )
        .detach();
    }

    fn bind_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, host, database, ssh_host, ssh_user) = (
            self.name.clone(),
            self.host.clone(),
            self.database.clone(),
            self.ssh_host.clone(),
            self.ssh_user.clone(),
        );
        self.bind_text(
            &name,
            |f, t| f.name = t.chars().take(128).collect(),
            window,
            cx,
        );
        self.bind_text(
            &host,
            |f, t| f.host = t.chars().take(253).collect(),
            window,
            cx,
        );
        self.bind_text(
            &database,
            |f, t| f.database_name = t.chars().take(256).collect(),
            window,
            cx,
        );
        self.bind_text(&ssh_host, |f, t| f.ssh_host = t.to_string(), window, cx);
        self.bind_text(&ssh_user, |f, t| f.ssh_username = t.to_string(), window, cx);

        cx.subscribe_in(
            &self.url.clone(),
            window,
            |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.url_text = state.read(cx).value().to_string();
                    this.url_notice = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.apply_url(window, cx),
                _ => {}
            },
        )
        .detach();

        for (number, state) in self.numbers.clone() {
            cx.subscribe_in(
                &state,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let raw = state.read(cx).value().to_string();
                    if let Some(value) = bounded_number(&raw, number.range()) {
                        number.set(&mut this.form, value);
                        if raw != value.to_string() {
                            state.update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
                        }
                    } else {
                        // Not a number: put the last good value back.
                        let current = number.get(&this.form).to_string();
                        state.update(cx, |s, cx| s.set_value(current, window, cx));
                    }
                    this.reset_status();
                    cx.notify();
                },
            )
            .detach();
        }
    }

    fn set_text(
        state: &Entity<InputState>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if state.read(cx).value() != text {
            state.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
        }
    }

    /// Pushes the form into every widget (after loading, engine changes, presets, URL fill).
    fn after_bulk_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_status();
        let f = self.form.clone();
        Self::set_text(&self.name, &f.name, window, cx);
        Self::set_text(&self.host, &f.host, window, cx);
        Self::set_text(&self.database, &f.database_name, window, cx);
        Self::set_text(&self.ssh_host, &f.ssh_host, window, cx);
        Self::set_text(&self.ssh_user, &f.ssh_username, window, cx);
        for (number, state) in self.numbers.clone() {
            Self::set_text(&state, &number.get(&f).to_string(), window, cx);
        }
        self.sync_widgets(window, cx);
    }

    /// Updates select options and values from the form and the vault lists.
    fn sync_widgets(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let f = self.form.clone();
        let opts = |items: Vec<(String, String)>| -> Vec<SelectOption> {
            items
                .into_iter()
                .map(|(v, l)| SelectOption::new(v, l))
                .collect()
        };
        let mut presets_list = vec![("".to_string(), "Custom / self-hosted".to_string())];
        presets_list
            .extend(presets::for_engine(f.engine).map(|p| (p.id.to_string(), p.label.to_string())));
        self.preset.update(cx, |s, cx| {
            s.set_options(opts(presets_list), cx);
            s.set_value(f.cloud_preset_id.clone(), cx);
        });
        self.environment.update(cx, |s, cx| {
            s.set_options(
                opts(
                    ENVIRONMENTS
                        .iter()
                        .map(|(v, l)| (v.to_string(), l.to_string()))
                        .collect(),
                ),
                cx,
            );
            s.set_value(f.environment.clone(), cx);
        });
        let mut credentials = vec![("".to_string(), "Prompt when connecting".to_string())];
        credentials.extend(
            self.credentials
                .iter()
                .map(|c| (c.id.clone(), format!("{} · {}", c.name, c.username))),
        );
        self.credential.update(cx, |s, cx| {
            s.set_options(opts(credentials), cx);
            s.set_value(f.credential_id.clone(), cx);
        });
        let modes: Vec<(String, String)> = f
            .engine
            .definition()
            .tls_modes
            .iter()
            .map(|m| (m.value.to_string(), m.label.to_string()))
            .collect();
        self.tls_mode.update(cx, |s, cx| {
            s.set_options(opts(modes), cx);
            s.set_value(f.ssl_mode.clone(), cx);
        });
        let tls_supported = f.supports(Capability::TlsCertificates);
        let mut certs = vec![(
            "".to_string(),
            if tls_supported {
                "System trust store / no client certificate"
            } else {
                "Use the engine/system trust configuration"
            }
            .to_string(),
        )];
        certs.extend(self.tls_certificates.iter().map(|c| {
            (
                c.id.clone(),
                format!(
                    "{}{}",
                    c.name,
                    if c.has_client_key { " · mTLS" } else { "" }
                ),
            )
        }));
        self.tls_cert.update(cx, |s, cx| {
            s.set_options(opts(certs), cx);
            s.set_value(f.tls_certificate_id.clone(), cx);
            s.set_disabled(!tls_supported, cx);
        });
        self.ssh_auth.update(cx, |s, cx| {
            s.set_options(
                opts(vec![
                    ("key".into(), "Vaulted private key".into()),
                    ("agent".into(), "ssh-agent / Pageant".into()),
                ]),
                cx,
            );
            s.set_value(f.ssh_auth_method.clone(), cx);
        });
        let mut keys = vec![("".to_string(), "Select a vaulted key".to_string())];
        keys.extend(self.ssh_keys.iter().map(|k| {
            (
                k.id.clone(),
                format!(
                    "{}{}",
                    k.name,
                    if k.is_encrypted { " · encrypted" } else { "" }
                ),
            )
        }));
        self.ssh_key.update(cx, |s, cx| {
            s.set_options(opts(keys), cx);
            s.set_value(f.ssh_key_id.clone(), cx);
        });
        self.ssh_policy.update(cx, |s, cx| {
            s.set_options(
                opts(vec![
                    ("strict".into(), "Strict (recommended)".into()),
                    (
                        "accept-new".into(),
                        "Trust first use; reject changes".into(),
                    ),
                ]),
                cx,
            );
            s.set_value(f.ssh_host_key_policy.clone(), cx);
        });
        cx.notify();
    }

    fn reset_status(&mut self) {
        self.test_success = None;
        self.diagnostics.clear();
    }

    // ----- data -----

    /// Re-reads the vault lists (also when the window regains focus or the vault changes).
    pub fn refresh_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let credentials = backend
            .call(|s| async move { dbplus_core::ops::credential::list_credentials(&s).await });
        let keys = backend.call(|s| async move { dbplus_core::ops::ssh::list_ssh_keys(&s).await });
        let certs =
            backend.call(|s| async move { dbplus_core::ops::tls::list_tls_certificates(&s).await });
        self.vault_reads += 1;
        let read = self.vault_reads;
        cx.spawn_in(window, async move |this, cx| {
            let (credentials, keys, certs) = (credentials.await, keys.await, certs.await);
            let _ = this.update_in(cx, |this, window, cx| match (credentials, keys, certs) {
                _ if this.vault_reads != read => {}
                (Ok(c), Ok(k), Ok(t)) => {
                    this.credentials = c;
                    this.ssh_keys = k;
                    this.tls_certificates = t;
                    this.sync_widgets(window, cx);
                }
                _ => log::error!("Could not load the vault lists"),
            });
        })
        .detach();
    }

    fn load(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let task = backend
            .call(|s| async move { dbplus_core::ops::connection::list_connections(&s).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await.and_then(|all| {
                all.into_iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| "Connection not found".to_string())
            });
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(connection) => {
                    this.form = ConnectionForm::from_connection(&connection);
                    this.after_bulk_change(window, cx);
                }
                Err(message) => cx.emit(EditorEvent::ShowError {
                    title: "Load Failed".into(),
                    message,
                }),
            });
        })
        .detach();
    }

    /// Sets the connection name (also what typing in the field does).
    pub fn set_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.form.name = name.to_string();
        self.after_bulk_change(window, cx);
    }

    pub fn set_environment(
        &mut self,
        environment: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.form.environment = environment.to_string();
        self.after_bulk_change(window, cx);
    }

    pub fn set_read_only(&mut self, read_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.form.read_only = read_only;
        self.after_bulk_change(window, cx);
    }

    /// "Fill fields" with `text` as if it had been pasted and submitted.
    pub fn fill_from_url(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.url_text = text.to_string();
        self.apply_url(window, cx);
    }

    pub fn form(&self) -> &ConnectionForm {
        &self.form
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn is_testing(&self) -> bool {
        self.testing.is_some()
    }

    pub fn diagnostics(&self) -> &[DiagnosticStage] {
        &self.diagnostics
    }

    pub fn change_engine(&mut self, engine: Engine, window: &mut Window, cx: &mut Context<Self>) {
        self.form.change_engine(engine);
        self.after_bulk_change(window, cx);
    }

    fn apply_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn browse_sqlite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                        let message = if message.is_empty() {
                            "Unable to run connection diagnostics".to_string()
                        } else {
                            message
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
                        message: if message.is_empty() { "Failed to save connection".into() } else { message },
                    }),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

// ----- rendering -----

fn section(t: &crate::theme::Tokens, title: &'static str) -> Div {
    v_flex()
        .mb(r(16.0))
        .p(r(16.0))
        .rounded(r(9.0))
        .bg(hsla(t.bg_secondary))
        .border_1()
        .border_color(hsla(t.border_color))
        .child(
            div()
                .mb(r(13.6))
                .text_size(r(14.4))
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
}

fn note(t: &crate::theme::Tokens, size: f32, text: impl Into<SharedString>) -> Div {
    div()
        .mt(r(8.0))
        .text_size(r(size))
        .text_color(hsla(t.text_muted))
        .child(text.into())
}

fn notice(t: &crate::theme::Tokens, error: bool, text: impl Into<SharedString>) -> Div {
    let (bg, border) = if error {
        (t.error.with_alpha(0.10), t.error.mix(45.0, t.border_color))
    } else {
        (
            t.accent_primary.with_alpha(0.08),
            t.accent_primary.mix(30.0, t.border_color),
        )
    };
    div()
        .mt(r(9.6))
        .px(r(10.0))
        .py(r(8.0))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(border))
        .bg(hsla(bg))
        .text_size(r(12.8))
        .line_height(relative(1.45))
        .text_color(hsla(if error {
            t.text_primary
        } else {
            t.text_secondary
        }))
        .child(text.into())
}

impl Render for ConnectionEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let f = self.form.clone();
        let focused =
            |state: &Entity<InputState>| state.read(cx).focus_handle(cx).is_focused(window);
        let sqlite = f.engine == Engine::Sqlite;

        // Engine picker.
        let engines = ENGINES.iter().map(|engine| {
            let engine = *engine;
            let active = f.engine == engine;
            v_flex()
                .id(("engine", engine as usize))
                .flex_1()
                .min_w_0()
                .items_center()
                .p(r(10.0))
                .rounded(r(8.0))
                .border_2()
                .border_color(hsla(if active {
                    t.accent_primary
                } else {
                    t.border_color
                }))
                .bg(hsla(if active {
                    t.accent_primary.with_alpha(0.12)
                } else {
                    t.bg_tertiary
                }))
                .cursor_pointer()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.change_engine(engine, window, cx)),
                )
                .child(db_icon::db_icon(engine, 27.0, None))
                .child(
                    div()
                        .mt(r(3.0))
                        .text_size(r(12.0))
                        .child(engine.definition().short_label),
                )
        });

        let target = section(&t, "Target and safety")
            .child(h_flex().gap(r(8.0)).mb(r(14.4)).children(engines))
            .when(!sqlite, |el| el.child(field(&t, "Cloud preset (optional)", self.preset.clone())))
            .children(f.preset().map(|p| note(&t, 12.16, p.hint).mt(r(7.0))))
            .children(f.engine.definition().runtime_requirement.map(|requirement| {
                div()
                    .mt(r(8.0))
                    .px(r(12.0))
                    .py(r(10.4))
                    .rounded(r(6.0))
                    .bg(hsla(t.accent_primary.with_alpha(0.10)))
                    .text_size(r(12.16))
                    .text_color(hsla(t.text_secondary))
                    .child(
                        h_flex()
                            .gap(r(4.0))
                            .flex_wrap()
                            .child(div().font_weight(FontWeight::BOLD).child(format!("{} runtime:", f.engine.definition().short_label)))
                            .child(requirement),
                    )
            }))
            .child(
                h_flex()
                    .items_start()
                    .gap(r(12.0))
                    .mt(r(14.4))
                    .child(field(&t, "Connection name", text_input(&t, &self.name, focused(&self.name))))
                    .child(field(&t, "Environment", self.environment.clone())),
            )
            .child(
                h_flex()
                    .id("read-only")
                    .items_center()
                    .gap(r(8.0))
                    .mt(r(14.4))
                    .p(r(9.0))
                    .rounded(r(6.0))
                    .bg(hsla(if f.read_only { Color::parse("#22c55e").map_or(t.success, |c| c.with_alpha(0.12)) } else { t.bg_tertiary }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.form.read_only = !this.form.read_only;
                        this.reset_status();
                        this.sync_widgets(window, cx);
                    }))
                    .child(checkbox_box(&t, f.read_only))
                    .child(
                        v_flex()
                            .child(div().font_weight(FontWeight::BOLD).child("Read-only connection"))
                            .child(
                                div()
                                    .mt(r(2.0))
                                    .text_size(r(12.8))
                                    .text_color(hsla(t.text_muted))
                                    .child("Enforced in the UI boundary, backend command layer, and database session."),
                            ),
                    ),
            );

        // Endpoint.
        let endpoint = if sqlite {
            section(&t, "Database endpoint").child(field(
                &t,
                "SQLite database file",
                h_flex()
                    .gap(r(8.0))
                    .child(
                        div()
                            .flex_1()
                            .child(text_input(&t, &self.host, focused(&self.host))),
                    )
                    .child(
                        button(
                            &t,
                            "browse",
                            h_flex()
                                .gap(r(6.0))
                                .child(icon(AppIcon::RiFolderOpenLine, 16.0, hsla(t.text_primary)))
                                .child("Browse"),
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.browse_sqlite(window, cx)),
                        ),
                    ),
            ))
        } else {
            let has_url = !self.url_text.trim().is_empty();
            let definition = f.engine.definition();
            let guide = f.shows_supabase_guide().then(|| {
                let endpoint = f.supabase();
                let project_ref = supabase_project_ref(&f.host);
                let list_item = |content: AnyElement| h_flex().items_start().gap(r(6.0)).child("•").child(div().flex_1().child(content));
                let code = |text: String| {
                    div()
                        .px(r(4.0))
                        .rounded(r(4.0))
                        .bg(hsla(t.bg_primary))
                        .text_color(hsla(t.text_primary))
                        .font_family(crate::ui::fonts::code(cx))
                        .child(text)
                };
                v_flex()
                    .mt(r(13.6))
                    .px(r(12.0))
                    .py(r(10.0))
                    .rounded(r(8.0))
                    .bg(hsla(t.bg_tertiary))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .text_size(r(12.8))
                    .line_height(relative(1.5))
                    .child(div().mb(r(4.0)).font_weight(FontWeight::BOLD).child("Supabase"))
                    .child(
                        v_flex()
                            .gap(r(4.0))
                            .text_color(hsla(t.text_secondary))
                            .child(list_item(
                                div()
                                    .child(match endpoint {
                                        Some(e) => supabase_guidance(e).to_string(),
                                        None => "Paste the connection string from Project Settings → Database, or enter the pooler host (<region>.pooler.supabase.com).".to_string(),
                                    })
                                    .into_any_element(),
                            ))
                            .children(project_ref.map(|r_| {
                                list_item(
                                    h_flex()
                                        .flex_wrap()
                                        .gap(r(4.0))
                                        .child("Pooler username for this project:")
                                        .child(code(format!("postgres.{r_}")))
                                        .into_any_element(),
                                )
                            }))
                            .child(list_item(
                                h_flex().flex_wrap().gap(r(4.0)).child("The database is usually").child(code("postgres".into())).into_any_element(),
                            ))
                            .when(f.tls_certificate_id.is_empty(), |el| {
                                el.child(list_item(
                                    h_flex()
                                        .flex_wrap()
                                        .gap(r(4.0))
                                        .child("Supabase certificates are issued by Supabase’s own CA. Download it from Project Settings → Database → SSL Configuration and add it as a TLS profile.")
                                        .child(
                                            div()
                                                .id("supabase-vault")
                                                .text_color(hsla(t.accent_primary))
                                                .underline()
                                                .cursor_pointer()
                                                .child("Open vault")
                                                .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::OpenVault))),
                                        )
                                        .into_any_element(),
                                ))
                            }),
                    )
                    .when(f.read_only && endpoint == Some(SupabaseEndpoint::TransactionPooler), |el| {
                        el.child(notice(
                            &t,
                            true,
                            "Read-only profiles cannot use the transaction pooler (port 6543). Use the session pooler on port 5432.",
                        ))
                    })
            });
            section(&t, "Database endpoint")
                .child(field(
                    &t,
                    "Paste a connection string (optional)",
                    h_flex().gap(r(8.0)).child(div().flex_1().child(text_input(&t, &self.url, focused(&self.url)))).child(
                        button(&t, "fill-fields", "Fill fields")
                            .when(!has_url, |el| el.opacity(0.5).cursor_not_allowed())
                            .when(has_url, |el| el.on_click(cx.listener(|this, _, window, cx| this.apply_url(window, cx)))),
                    ),
                ))
                .children(self.url_notice.as_ref().map(|n| notice(&t, n.error, n.text.clone())))
                .child(
                    h_flex()
                        .gap(r(12.0))
                        .mt(r(13.6))
                        .child(field(&t, "Host", text_input(&t, &self.host, focused(&self.host))))
                        .child(field(&t, "Port", text_input(&t, &self.port_input(), focused(&self.port_input())))),
                )
                .child(
                    div().mt(r(13.6)).child(field(
                        &t,
                        format!("{}{}", definition.database_field_label, if f.engine == Engine::Oracle { "" } else { " (optional)" }),
                        text_input(&t, &self.database, focused(&self.database)),
                    )),
                )
                .children(guide)
                .when(f.shows_pooler_warning(), |el| {
                    el.child(notice(
                        &t,
                        true,
                        "Read-only profiles cannot use a transaction-mode pooler (this looks like a Neon -pooler host). Use the direct endpoint instead.",
                    ))
                })
        };

        // Authentication and TLS.
        let auth =
            (!sqlite).then(|| {
                section(&t, "Authentication and TLS")
                    .child(
                        h_flex()
                            .gap(r(12.0))
                            .child(field(&t, "Database credential", self.credential.clone()))
                            .child(field(&t, "TLS verification", self.tls_mode.clone())),
                    )
                    .child(
                        h_flex()
                            .gap(r(12.0))
                            .mt(r(13.6))
                            .items_end()
                            .child(field(
                                &t,
                                "TLS certificate profile (optional)",
                                self.tls_cert.clone(),
                            ))
                            .child(button(&t, "manage-vault", "Manage vault").on_click(
                                cx.listener(|_, _, _, cx| cx.emit(EditorEvent::OpenVault)),
                            )),
                    )
            });

        // SSH tunnel.
        let ssh = (!sqlite).then(|| {
            section(&t, "SSH tunnel")
                .child(
                    h_flex()
                        .id("ssh-toggle")
                        .items_center()
                        .gap(r(8.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.form.ssh_enabled = !this.form.ssh_enabled;
                            this.reset_status();
                            this.sync_widgets(window, cx);
                        }))
                        .child(checkbox_box(&t, f.ssh_enabled))
                        .child(div().font_weight(FontWeight::BOLD).child("Connect through OpenSSH")),
                )
                .when(f.ssh_enabled, |el| {
                    el.child(
                        v_flex()
                            .mt(r(14.4))
                            .child(
                                h_flex()
                                    .gap(r(12.0))
                                    .child(field(&t, "SSH host", text_input(&t, &self.ssh_host, focused(&self.ssh_host))))
                                    .child(field(&t, "SSH port", text_input(&t, &self.number(Number::SshPort), false)))
                                    .child(field(&t, "SSH username", text_input(&t, &self.ssh_user, focused(&self.ssh_user)))),
                            )
                            .child(
                                h_flex()
                                    .gap(r(12.0))
                                    .mt(r(13.6))
                                    .child(field(&t, "Authentication", self.ssh_auth.clone()))
                                    .when(f.ssh_auth_method == "key", |el| el.child(field(&t, "Private key", self.ssh_key.clone())))
                                    .child(field(&t, "Host-key policy", self.ssh_policy.clone())),
                            )
                            .child(note(
                                &t,
                                12.0,
                                "Password authentication is disabled. Encrypted key passphrases are fetched by a one-shot askpass helper directly from the OS vault.",
                            )),
                    )
                })
        });

        // Budgets.
        let budget = |label: &'static str, number: Number| {
            field(&t, label, text_input(&t, &self.number(number), false)).min_w(r(110.0))
        };
        let budgets = section(&t, "Query and connection budgets")
            .child(
                v_flex()
                    .gap(r(12.0))
                    .child(h_flex().gap(r(12.0)).child(budget("Connect (seconds)", Number::Connect)).child(budget("Query (seconds)", Number::Query)).child(budget("Maximum result rows", Number::Rows)))
                    .child(h_flex().gap(r(12.0)).child(budget("Maximum result (MiB)", Number::ResultMib)).child(budget("Idle pool (seconds)", Number::Idle)).child(budget("SSH (seconds)", Number::SshTimeout))),
            )
            .child(note(
                &t,
                12.0,
                "Budgets apply independently to every raw query. A one-time relaxed run still has a hard 15-minute, 100,000-row, and 100 MiB safety ceiling.",
            ));

        // Diagnostics.
        let diagnostics = (!self.diagnostics.is_empty()).then(|| {
            let rows =
                self.diagnostics.iter().map(|stage| {
                    let (glyph, color) = match stage.status.as_str() {
                        "passed" => ("●", "#22c55e"),
                        "failed" => ("×", "#ef4444"),
                        "cancelled" => ("■", "#f59e0b"),
                        _ => ("!", "#f59e0b"),
                    };
                    let color = Color::parse(color).unwrap_or(t.text_secondary);
                    h_flex()
                        .items_start()
                        .gap(r(8.0))
                        .p(r(7.0))
                        .rounded(r(5.0))
                        .bg(hsla(t.bg_tertiary))
                        .text_size(r(12.48))
                        .child(
                            div()
                                .w(r(22.0))
                                .flex_none()
                                .text_color(hsla(color))
                                .child(glyph),
                        )
                        .child(
                            div()
                                .w(r(170.0))
                                .flex_none()
                                .font_weight(FontWeight::BOLD)
                                .child(stage.stage.clone()),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .text_color(hsla(t.text_secondary))
                                .child(stage.message.clone())
                                .when(!stage.recovery.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .mt(r(3.0))
                                            .text_color(hsla(t.text_muted))
                                            .child(stage.recovery.clone()),
                                    )
                                }),
                        )
                        .child(div().text_color(hsla(t.text_muted)).child(
                            if stage.duration_ms > 0 {
                                format!("{} ms", stage.duration_ms)
                            } else {
                                String::new()
                            },
                        ))
                });
            section(&t, "Connection diagnostics").child(v_flex().gap(r(7.0)).children(rows))
        });

        // Footer.
        let testing = self.testing.is_some();
        let test_border = if testing {
            Color::parse("#d97706")
        } else if self.test_success == Some(true) {
            Color::parse("#22c55e")
        } else if self.test_success == Some(false) {
            Color::parse("#ef4444")
        } else {
            None
        }
        .unwrap_or(t.border_color);
        let (test_icon, test_label) = if testing {
            (AppIcon::IoFlaskOutline, "Cancel diagnostics")
        } else if self.test_success == Some(true) {
            (AppIcon::RiShieldCheckLine, "Checks passed")
        } else {
            (AppIcon::IoFlaskOutline, "Test & diagnose")
        };
        let footer = h_flex()
            .gap(r(10.0))
            .px(r(24.0))
            .py(r(14.4))
            .bg(hsla(t.bg_secondary))
            .border_t_1()
            .border_color(hsla(t.border_color))
            .child(
                button(
                    &t,
                    "test",
                    h_flex()
                        .gap(r(7.0))
                        .child(icon(test_icon, 16.0, hsla(t.text_primary)))
                        .child(test_label),
                )
                .min_w(r(175.0))
                .border_color(hsla(test_border))
                .on_click(cx.listener(|this, _, window, cx| this.test_connection(window, cx))),
            )
            .child(div().flex_1())
            .child(
                button(&t, "cancel", "Cancel")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Close))),
            )
            .child(
                button(
                    &t,
                    "save",
                    h_flex()
                        .gap(r(7.0))
                        .child(icon(AppIcon::CiFloppyDisk, 18.0, gpui_kit::white()))
                        .child(if self.saving { "Saving…" } else { "Save" }),
                )
                .min_w(r(120.0))
                .bg(hsla(t.accent_primary))
                .border_0()
                .text_color(gpui_kit::white())
                .hover(move |s| s.bg(hsla(t.accent_hover)))
                .when(self.saving, |el| {
                    el.cursor(CursorStyle::OperationNotAllowed)
                })
                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );

        v_flex()
            .size_full()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .text_size(r(14.0))
            .child(
                v_flex()
                    .px(r(24.0))
                    .py(r(17.6))
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .child(
                        div().text_size(r(18.4)).font_weight(FontWeight::BOLD).child(if self.connection_id.is_some() {
                            "Edit Connection"
                        } else {
                            "New Secure Connection"
                        }),
                    )
                    .child(
                        div()
                            .mt(r(4.0))
                            .text_size(r(12.48))
                            .text_color(hsla(t.text_muted))
                            .child("Secrets stay in the operating-system vault; connection profiles contain metadata only."),
                    ),
            )
            .child(
                div()
                    .id("connection-editor-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(r(24.0))
                    .py(r(20.0))
                    .child(v_flex().child(target).child(endpoint).children(auth).children(ssh).child(budgets).children(diagnostics)),
            )
            .child(footer)
    }
}

impl ConnectionEditor {
    fn number(&self, which: Number) -> Entity<InputState> {
        self.numbers
            .iter()
            .find(|(n, _)| std::mem::discriminant(n) == std::mem::discriminant(&which))
            .map(|(_, s)| s.clone())
            .expect("every number input exists")
    }

    fn port_input(&self) -> Entity<InputState> {
        self.number(Number::Port)
    }
}

/// `db.<ref>.supabase.co` → `<ref>`; pooler hosts carry no ref.
fn supabase_project_ref(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let inner = host.strip_prefix("db.")?.strip_suffix(".supabase.co")?;
    (!inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| inner.to_string())
}
