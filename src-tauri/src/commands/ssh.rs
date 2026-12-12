use crate::db::AppState;
use crate::models::SshKey;
use dbplus_core::ops;
pub use dbplus_core::ops::ssh::*;
use tauri::State;

#[tauri::command]
pub async fn save_ssh_key(
    state: State<'_, AppState>,
    name: String,
    private_key: String,
    passphrase: Option<String>,
) -> Result<String, String> {
    ops::ssh::save_ssh_key(&state, name, private_key, passphrase).await
}

#[tauri::command]
pub async fn list_ssh_keys(state: State<'_, AppState>) -> Result<Vec<SshKey>, String> {
    ops::ssh::list_ssh_keys(&state).await
}

#[tauri::command]
pub async fn delete_ssh_key(state: State<'_, AppState>, id: String) -> Result<(), String> {
    ops::ssh::delete_ssh_key(&state, id).await
}
