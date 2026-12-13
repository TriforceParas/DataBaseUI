//! The vault window over a throw-away store and an in-memory keyring (the real OS vault is never
//! touched). `DEMO=list|form cargo run --release --example vault_demo`

use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::vault::{Kind, VaultWindow};
use dbplus_app::windows::WindowKind;
use gpui_kit::*;

struct Root {
    vault: Entity<VaultWindow>,
    dialogs: Entity<DialogHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.vault.clone())
            .child(self.dialogs.clone())
    }
}

fn main() {
    sqlx::any::install_default_drivers();
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    let mode = std::env::var("DEMO").unwrap_or_else(|_| "list".into());
    let dir = std::env::temp_dir().join(format!("dbplus-vault-demo-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    let state = booted.backend.state().clone();
    booted.backend.block_on(async move {
        use dbplus_core::ops::credential::save_credential;
        save_credential(
            &state,
            "Production access".into(),
            "app_user".into(),
            "x".into(),
        )
        .await
        .expect("seed");
        save_credential(
            &state,
            "Analytics read-only".into(),
            "reader".into(),
            "x".into(),
        )
        .await
        .expect("seed");
        let tls =
            dbplus_core::ops::tls::save_tls_certificate(&state, "AWS CA".into(), None, None, None)
                .await;
        let _ = tls;
    });
    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_global(Services::new(booted));
            gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
            let options = WindowKind::Vault.options(Some("Vault demo"), cx);
            gpui_kit::open_window(options, cx, move |window, cx| {
                let vault = cx.new(|cx| VaultWindow::new(window, cx));
                if mode == "form" {
                    vault.update(cx, |v, cx| v.open_form(Kind::Tls, window, cx));
                }
                let dialogs = cx.new(|cx| DialogHost::new(window, cx));
                cx.new(|_| Root { vault, dialogs })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
