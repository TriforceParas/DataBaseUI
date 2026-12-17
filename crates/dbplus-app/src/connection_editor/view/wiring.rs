//! Wiring the inputs to the form, and pushing form changes back into the widgets.

use super::*;

impl ConnectionEditor {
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

    pub(super) fn bind_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn after_bulk_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn sync_widgets(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn reset_status(&mut self) {
        self.test_success = None;
        self.diagnostics.clear();
    }
}
