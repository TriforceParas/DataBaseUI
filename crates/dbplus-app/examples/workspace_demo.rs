//! A workspace window on a throw-away SQLite database with a few tables.
//! `cargo run --release --example workspace_demo`

use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use gpui_kit::*;

fn main() {
    sqlx::any::install_default_drivers();
    let dir = std::env::temp_dir().join(format!("dbplus-ws-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shop.sqlite");
    sqlx_seed(&file);
    let booted = boot(&dir.join("store")).expect("boot");
    let state = booted.backend.state().clone();
    let path = file.to_string_lossy().to_string();
    let connection = booted.backend.block_on(async move {
        let id = dbplus_core::ops::connection::save_connection(
            &state,
            "Shop (SQLite)".into(),
            "sqlite".into(),
            path,
            0,
            None,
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
            "staging".into(),
            false,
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
        dbplus_core::ops::connection::connection_by_id(&state, id)
            .await
            .expect("load")
    });
    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_global(Services::new(booted));
            gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
            dbplus_app::shell::open_workspace(connection, None, cx);
            if let Ok(table) = std::env::var("DEMO_TABLE") {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(700))
                        .await;
                    cx.update(|cx| {
                        for handle in cx.windows() {
                            if let Some(root) = handle.downcast::<dbplus_app::shell::WindowRoot>() {
                                let _ = root.update(cx, |root, _, cx| {
                                    if let Ok(ws) =
                                        root.content()
                                            .clone()
                                            .downcast::<dbplus_app::workspace::WorkspaceWindow>()
                                    {
                                        ws.update(cx, |ws, cx| ws.open_table(&table, cx));
                                    }
                                });
                            }
                        }
                    });
                })
                .detach();
            }
            cx.activate(true);
        });
}

fn sqlx_seed(file: &std::path::Path) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        use sqlx::Connection as _;
        let url = format!("sqlite://{}?mode=rwc", file.display());
        let mut c = sqlx::SqliteConnection::connect(&url).await.unwrap();
        for sql in [
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT, created_at TEXT)",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id), total REAL, status TEXT)",
            "CREATE TABLE products (id INTEGER PRIMARY KEY, title TEXT, price REAL, in_stock INTEGER)",
            "INSERT INTO users (name,email,created_at) VALUES ('Ada','ada@example.com','2026-01-02'),('Linus','linus@example.com','2026-02-03'),('Grace',NULL,'2026-03-04')",
            "INSERT INTO orders (user_id,total,status) VALUES (1,19.99,'paid'),(2,5.5,'pending'),(1,120.0,'shipped')",
            "INSERT INTO products (title,price,in_stock) VALUES ('Keyboard',49.0,1),('Mouse',19.5,0)",
        ] {
            sqlx::query(sql).execute(&mut c).await.unwrap();
        }
    });
}
