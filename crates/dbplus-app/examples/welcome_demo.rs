//! The welcome screen over a throw-away app store (never the real one).
//! `DEMO=empty|full cargo run --release --example welcome_demo`

use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::toasts::ToastHost;
use dbplus_app::ui::loader::LoaderHost;
use dbplus_app::welcome::WelcomeScreen;
use dbplus_app::windows::WindowKind;
use gpui_kit::*;

struct Root {
    welcome: Entity<WelcomeScreen>,
    loader: Entity<LoaderHost>,
    dialogs: Entity<DialogHost>,
    toasts: Entity<ToastHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.welcome.clone())
            .child(self.loader.clone())
            .child(self.dialogs.clone())
            .child(self.toasts.clone())
    }
}

fn seed(booted: &dbplus_app::startup::Booted, full: bool) {
    if !full {
        return;
    }
    type Row<'a> = (
        &'a str,
        &'a str,
        &'a str,
        i32,
        Option<&'a str>,
        &'a str,
        bool,
        &'a str,
    );
    let rows: [Row; 6] = [
        (
            "Analytics warehouse",
            "postgres",
            "analytics.internal.example.com",
            5432,
            Some("warehouse"),
            "production",
            false,
            "2026-12-13 14:48:00",
        ),
        (
            "Orders (staging)",
            "mysql",
            "10.0.4.17",
            3306,
            Some("orders"),
            "development",
            false,
            "2026-12-12 09:00:00",
        ),
        (
            "Reporting replica",
            "postgres",
            "replica.example.com",
            5432,
            Some("reports"),
            "production",
            true,
            "2026-12-08 09:00:00",
        ),
        (
            "Local notes",
            "sqlite",
            "/home/me/data/notes.db",
            0,
            None,
            "development",
            false,
            "2026-10-01 09:00:00",
        ),
        (
            "Legacy ERP",
            "mssql",
            "erp.example.com",
            1433,
            Some("erp"),
            "development",
            false,
            "2025-03-01 09:00:00",
        ),
        (
            "Never opened",
            "oracle",
            "oracle.example.com",
            1521,
            Some("XE"),
            "development",
            false,
            "",
        ),
    ];
    for (name, db, host, port, database, env, read_only, opened) in rows {
        let state = booted.backend.state().clone();
        let (name, db, host, env) = (
            name.to_string(),
            db.to_string(),
            host.to_string(),
            env.to_string(),
        );
        let database = database.map(str::to_string);
        let opened = opened.to_string();
        booted.backend.block_on(async move {
            dbplus_core::ops::connection::save_connection(
                &state,
                name.clone(),
                db,
                host,
                port,
                database,
                None,
                None,
                None,
                false,
                None,
                None,
                None,
                None,
                None,
                "key".into(),
                env,
                read_only,
                10,
                30,
                1000,
                10_485_760,
                300,
                10,
                None,
            )
            .await
            .expect("seed");
            if !opened.is_empty() {
                sqlx::query("UPDATE connections SET last_opened_at = ? WHERE name = ?")
                    .bind(opened)
                    .bind(name)
                    .execute(&state.db)
                    .await
                    .expect("seed time");
            }
        });
    }
}

fn main() {
    sqlx::any::install_default_drivers();
    let full = std::env::var("DEMO").map(|v| v != "empty").unwrap_or(true);
    let dir = std::env::temp_dir().join(format!("dbplus-welcome-demo-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    seed(&booted, full);

    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_global(Services::new(booted));
            gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
            let options = WindowKind::Main.options(Some("Welcome demo"), cx);
            gpui_kit::open_window(options, cx, |window, cx| {
                let welcome = cx.new(|cx| WelcomeScreen::new(window, cx));
                let loader = cx.new(|cx| LoaderHost::new(window, cx));
                let dialogs = cx.new(|cx| DialogHost::new(window, cx));
                let toasts = cx.new(|cx| ToastHost::new(window, cx));
                cx.new(|_| Root {
                    welcome,
                    loader,
                    dialogs,
                    toasts,
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
