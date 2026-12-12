use crate::db::AppState;
use crate::models::{TableTag, Tag};
use dbplus_core::ops;
use tauri::State;

#[tauri::command]
pub async fn create_tag(
    state: State<'_, AppState>,
    name: String,
    color: String,
    connection_id: Option<i64>,
    database_name: Option<String>,
) -> Result<i64, String> {
    ops::tag::create_tag(&state, name, color, connection_id, database_name).await
}

#[tauri::command]
pub async fn update_tag(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    color: String,
) -> Result<(), String> {
    ops::tag::update_tag(&state, id, name, color).await
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    ops::tag::delete_tag(&state, id).await
}

#[tauri::command]
pub async fn get_tags(
    state: State<'_, AppState>,
    connection_id: Option<i64>,
    database_name: Option<String>,
) -> Result<Vec<Tag>, String> {
    ops::tag::get_tags(&state, connection_id, database_name).await
}

#[tauri::command]
pub async fn assign_tag(
    state: State<'_, AppState>,
    connection_id: i64,
    table_name: String,
    database_name: String,
    tag_id: i64,
) -> Result<(), String> {
    ops::tag::assign_tag(&state, connection_id, table_name, database_name, tag_id).await
}

#[tauri::command]
pub async fn remove_tag_from_table(
    state: State<'_, AppState>,
    connection_id: i64,
    table_name: String,
    database_name: String,
    tag_id: i64,
) -> Result<(), String> {
    ops::tag::remove_tag_from_table(&state, connection_id, table_name, database_name, tag_id).await
}

#[tauri::command]
pub async fn get_table_tags(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
) -> Result<Vec<TableTag>, String> {
    ops::tag::get_table_tags(&state, connection_id, database_name).await
}
