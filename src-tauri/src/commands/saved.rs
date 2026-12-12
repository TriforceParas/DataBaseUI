use crate::db::AppState;
use crate::models::SavedQuery;
use dbplus_core::ops;
use tauri::State;

#[tauri::command]
pub async fn save_query(
    state: State<'_, AppState>,
    name: String,
    query: String,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<i64, String> {
    ops::saved::save_query(&state, name, query, connection_id, database_name).await
}

#[tauri::command]
pub async fn list_queries(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<Vec<SavedQuery>, String> {
    ops::saved::list_queries(&state, connection_id, database_name).await
}

#[tauri::command]
pub async fn delete_query(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    ops::saved::delete_query(&state, id).await
}

#[tauri::command]
pub async fn update_query(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    query: String,
) -> Result<(), String> {
    ops::saved::update_query(&state, id, name, query).await
}
