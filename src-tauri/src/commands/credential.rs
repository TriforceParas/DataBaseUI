use crate::db::AppState;
use crate::models::Credential;
use dbplus_core::ops;
use tauri::State;

#[tauri::command]
pub async fn save_credential(
    state: State<'_, AppState>,
    name: String,
    username: String,
    password: String,
) -> Result<String, String> {
    ops::credential::save_credential(&state, name, username, password).await
}

#[tauri::command]
pub async fn list_credentials(state: State<'_, AppState>) -> Result<Vec<Credential>, String> {
    ops::credential::list_credentials(&state).await
}

#[tauri::command]
pub async fn delete_credential(state: State<'_, AppState>, id: String) -> Result<(), String> {
    ops::credential::delete_credential(&state, id).await
}
