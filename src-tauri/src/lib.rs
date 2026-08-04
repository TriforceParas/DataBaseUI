mod commands;
mod db;
mod models;
mod services;
mod utils;

use db::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            // Connection
            commands::connection::save_connection,
            commands::connection::list_connections,
            commands::connection::export_connection_profiles,
            commands::connection::import_connection_profiles,
            commands::connection::verify_connection_config,
            commands::connection::diagnose_connection_config,
            commands::connection::cancel_connection_diagnostics,
            commands::connection::verify_connection_by_id,
            commands::connection::verify_connection_manual,
            commands::connection::delete_connection,
            commands::connection::update_connection,
            commands::connection::get_connection_string,
            // Credentials
            commands::credential::save_credential,
            commands::credential::list_credentials,
            commands::credential::delete_credential,
            commands::credential::update_credential,
            commands::ssh::save_ssh_key,
            commands::ssh::list_ssh_keys,
            commands::ssh::delete_ssh_key,
            commands::tls::save_tls_certificate,
            commands::tls::list_tls_certificates,
            commands::tls::delete_tls_certificate,
            // DB Ops
            commands::db_ops::get_tables,
            commands::db_ops::execute_query,
            commands::db_ops::get_columns,
            commands::db_ops::get_table_schema,
            commands::db_ops::truncate_table,
            commands::db_ops::drop_table,
            commands::db_ops::duplicate_table,
            commands::db_ops::get_databases,
            commands::db_ops::export_schema,
            commands::db_ops::import_schema,
            commands::db_ops::create_database,
            commands::db_ops::duplicate_database,
            commands::db_ops::delete_database,
            commands::db_ops::get_table_data,
            commands::db_ops::create_table,
            // CRUD Operations
            commands::crud::update_record,
            commands::crud::delete_record,
            commands::crud::insert_record,
            commands::crud::preview_batch_changes,
            commands::crud::cancel_change_operation,
            commands::crud::apply_batch_changes,
            // Tags
            commands::tag::create_tag,
            commands::tag::update_tag,
            commands::tag::delete_tag,
            commands::tag::get_tags,
            commands::tag::assign_tag,
            commands::tag::remove_tag_from_table,
            commands::tag::get_table_tags,
            // Sidebar
            commands::sidebar::get_sidebar_view,
            // Saved Items
            commands::saved::save_query,
            commands::saved::list_queries,
            commands::saved::delete_query,
            commands::saved::update_query,
            commands::saved::save_function,
            commands::saved::list_functions,
            commands::saved::delete_function,
            commands::saved::update_function,
            // Window
            commands::window::open_connection_window,
            commands::window::open_error_window,
            commands::window::take_window_error,
            commands::window::open_loading_window,
            commands::window::close_loading_window,
            commands::window::report_frontend_error,
            // Filters
            commands::filter::save_table_filters,
            commands::filter::get_table_filters,
            commands::filter::delete_table_filters,
            // Structured, redacted local events
            commands::logging::record_app_event,
            commands::logging::list_app_events,
            commands::logging::clear_app_events,
            // Session
            commands::session::create_session,
            commands::session::close_session,
            commands::session::check_session_health,
        ])
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            // Initialize updater plugin (desktop only)
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;

            // Initialize process plugin for restart after update
            app.handle().plugin(tauri_plugin_process::init())?;

            // Initialize the application database before exposing any commands.
            // Failing closed avoids starting a partially initialized application
            // where state-backed commands could panic or behave unpredictably.
            let handle = app.handle().clone();
            let pool = tauri::async_runtime::block_on(db::init_db(&handle))
                .map_err(std::io::Error::other)?;
            handle.manage(AppState::new(pool));

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Serves a single OpenSSH askpass request without starting the desktop runtime.
pub fn run_ssh_askpass(key_id: &str) -> Result<(), String> {
    commands::ssh::run_askpass_helper(key_id)
}
