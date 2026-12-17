//! A panic is stored as an application error event. Own test binary: the hook is process-wide.

use std::sync::Arc;
use std::time::Duration;

use dbplus_app::backend::{build_runtime, BackendHandle};
use dbplus_app::error_report::install_panic_hook;
use dbplus_core::db::{init_db, AppState};

#[test]
fn a_panic_is_recorded_without_its_message() {
    let dir = std::env::temp_dir().join(format!("dbplus-panic-{}", std::process::id()));
    let runtime = build_runtime().unwrap();
    let pool = runtime.block_on(init_db(&dir)).unwrap();
    let backend = BackendHandle::new(runtime.clone(), Arc::new(AppState::new(pool.clone())));

    install_panic_hook(backend);
    let _ = std::panic::catch_unwind(|| panic!("SELECT secret FROM customers"));
    let _ = std::panic::take_hook();

    let mut rows = Vec::new();
    for _ in 0..50 {
        rows = runtime
            .block_on(
                sqlx::query_as::<_, (String, String, String)>(
                    "SELECT event, component, COALESCE(error_code, '') FROM app_events",
                )
                .fetch_all(&pool),
            )
            .unwrap();
        if !rows.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        rows,
        [(
            "application.error".to_string(),
            "frontend".to_string(),
            "unknown".to_string()
        )]
    );

    let all: Vec<(String,)> = runtime
        .block_on(
            sqlx::query_as("SELECT event || component || level || outcome FROM app_events")
                .fetch_all(&pool),
        )
        .unwrap();
    assert!(
        !format!("{all:?}").contains("secret"),
        "the panic message must not be stored"
    );
    let _ = std::fs::remove_dir_all(dir);
}
