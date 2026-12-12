use crate::db::AppState;
use dbplus_core::ops;
pub use dbplus_core::ops::sidebar::*;
use tauri::State;

#[tauri::command]
pub async fn get_sidebar_view(
    state: State<'_, AppState>,
    connection_string: Option<String>,
    connection_id: Option<i64>,
    database_name: Option<String>,
    search_query: Option<String>,
) -> Result<SidebarView, String> {
    ops::sidebar::get_sidebar_view(
        &state,
        connection_string,
        connection_id,
        database_name,
        search_query,
    )
    .await
}
