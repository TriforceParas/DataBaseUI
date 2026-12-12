use crate::commands::filter::FilterGroup;
use crate::db::AppState;
use crate::models::{ColumnSchema, QueryResult};
use crate::services::filter_sql::SortState;
use crate::services::schema_sql::ForeignKeyInput;
use dbplus_core::ops;
pub use dbplus_core::ops::db_ops::*;
use tauri::{self, State};

#[tauri::command]
pub async fn execute_query(
    state: State<'_, AppState>,
    connection_string: String,
    query: String,
    budget_override_confirmation: Option<String>,
    safety_confirmation: Option<String>,
) -> Result<Vec<QueryResult>, String> {
    ops::db_ops::execute_query(
        &state,
        connection_string,
        query,
        budget_override_confirmation,
        safety_confirmation,
    )
    .await
}

#[tauri::command]
pub async fn get_columns(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_columns(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn get_tables(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_tables(&state, connection_string).await
}

#[tauri::command]
pub async fn get_table_schema(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<ColumnSchema>, String> {
    ops::db_ops::get_table_schema(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn truncate_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    ops::db_ops::truncate_table(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn drop_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    ops::db_ops::drop_table(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn duplicate_table(
    state: State<'_, AppState>,
    connection_string: String,
    source_table: String,
    new_table: String,
    include_data: bool,
) -> Result<(), String> {
    ops::db_ops::duplicate_table(
        &state,
        connection_string,
        source_table,
        new_table,
        include_data,
    )
    .await
}

#[tauri::command]
pub async fn get_databases(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_databases(&state, connection_string).await
}

#[tauri::command]
pub async fn create_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    ops::db_ops::create_database(&state, connection_string, database_name).await
}

#[tauri::command]
pub async fn duplicate_database(
    state: State<'_, AppState>,
    connection_string: String,
    source_database: String,
    target_database: String,
) -> Result<(), String> {
    ops::db_ops::duplicate_database(&state, connection_string, source_database, target_database)
        .await
}

#[tauri::command]
pub async fn create_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    columns: Vec<ColumnSchema>,
    foreign_keys: Vec<ForeignKeyInput>,
) -> Result<(), String> {
    ops::db_ops::create_table(&state, connection_string, table_name, columns, foreign_keys).await
}

#[tauri::command]
pub async fn delete_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    ops::db_ops::delete_database(&state, connection_string, database_name).await
}

#[tauri::command]
pub async fn get_table_data(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    page: i32,
    page_size: i32,
    filters: FilterGroup,
    sort: Option<SortState>,
) -> Result<TableDataResponse, String> {
    ops::db_ops::get_table_data(
        &state,
        connection_string,
        table_name,
        page,
        page_size,
        filters,
        sort,
    )
    .await
}

#[tauri::command]
pub async fn export_schema(
    state: State<'_, AppState>,
    window: tauri::Window,
    connection_string: String,
    directory_path: String,
) -> Result<String, String> {
    use tauri_plugin_fs::FsExt;
    let scope = window.fs_scope();
    ops::db_ops::export_schema(
        &state,
        &move |path| scope.is_allowed(path),
        connection_string,
        directory_path,
    )
    .await
}

#[tauri::command]
pub async fn import_schema(
    state: State<'_, AppState>,
    window: tauri::Window,
    connection_string: String,
    directory_path: String,
) -> Result<String, String> {
    use tauri_plugin_fs::FsExt;
    let scope = window.fs_scope();
    ops::db_ops::import_schema(
        &state,
        &move |path| scope.is_allowed(path),
        connection_string,
        directory_path,
    )
    .await
}
