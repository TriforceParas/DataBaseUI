// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Ok(key_id) = std::env::var("DBPLUS_SSH_ASKPASS_KEY_ID") {
        let _ = app_lib::run_ssh_askpass(&key_id);
        return;
    }
    sqlx::any::install_default_drivers();
    app_lib::run();
}
