use crate::db::AppState;
pub use dbplus_core::filter::*;
use dbplus_core::ops;
use tauri::State;

#[tauri::command]
pub async fn save_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
    filters: FilterGroup,
) -> Result<(), String> {
    ops::filter::save_table_filters(&state, connection_id, database_name, table_name, filters).await
}

#[tauri::command]
pub async fn get_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> Result<FilterGroup, String> {
    ops::filter::get_table_filters(&state, connection_id, database_name, table_name).await
}

#[tauri::command]
pub async fn delete_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> Result<(), String> {
    ops::filter::delete_table_filters(&state, connection_id, database_name, table_name).await
}
