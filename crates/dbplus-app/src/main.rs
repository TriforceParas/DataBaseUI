// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // OpenSSH calls this binary as its askpass helper; answer and exit without starting any UI.
    if let Ok(key_id) = std::env::var("DBPLUS_SSH_ASKPASS_KEY_ID") {
        let _ = dbplus_core::ops::ssh::run_askpass_helper(&key_id);
        return;
    }
    sqlx::any::install_default_drivers();
    dbplus_app::app::run();
}
