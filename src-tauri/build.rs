use tauri_build::{AppManifest, Attributes};

const COMMANDS: &[&str] = &[
    "save_connection",
    "list_connections",
    "export_connection_profiles",
    "import_connection_profiles",
    "diagnose_connection_config",
    "cancel_connection_diagnostics",
    "verify_connection_by_id",
    "verify_connection_manual",
    "delete_connection",
    "update_connection",
    "get_connection_string",
    "save_credential",
    "list_credentials",
    "delete_credential",
    "save_ssh_key",
    "list_ssh_keys",
    "delete_ssh_key",
    "save_tls_certificate",
    "list_tls_certificates",
    "delete_tls_certificate",
    "get_tables",
    "execute_query",
    "get_columns",
    "get_table_schema",
    "truncate_table",
    "drop_table",
    "duplicate_table",
    "get_databases",
    "export_schema",
    "import_schema",
    "create_database",
    "duplicate_database",
    "delete_database",
    "get_table_data",
    "create_table",
    "update_record",
    "delete_record",
    "preview_batch_changes",
    "cancel_change_operation",
    "apply_batch_changes",
    "create_tag",
    "update_tag",
    "delete_tag",
    "get_tags",
    "assign_tag",
    "remove_tag_from_table",
    "get_table_tags",
    "get_sidebar_view",
    "save_query",
    "list_queries",
    "delete_query",
    "update_query",
    "open_connection_window",
    "open_error_window",
    "take_window_error",
    "open_loading_window",
    "close_loading_window",
    "report_frontend_error",
    "save_table_filters",
    "get_table_filters",
    "delete_table_filters",
    "record_app_event",
    "list_app_events",
    "clear_app_events",
    "create_session",
    "close_session",
    "check_session_health",
];

fn main() {
    // Without a devUrl, `tauri dev` embeds the built frontend at compile time. Rebuild whenever
    // it changes so a fresh `vite build` is never shipped with stale assets. Skipped when the
    // folder is absent (the Linux dev flow builds to /tmp), since Cargo treats a missing path
    // as always changed.
    if std::path::Path::new("../dist").exists() {
        println!("cargo:rerun-if-changed=../dist");
    }
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(COMMANDS)))
        .expect("failed to build Tauri application");
}
