use crate::AppState;
use dbplus_core::ops;
pub use dbplus_core::ops::crud::*;
use tauri::State;

#[tauri::command]
pub async fn update_record(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
    updates: Vec<CellUpdate>,
) -> Result<u64, String> {
    ops::crud::update_record(&state, connection_string, table_name, identifier, updates).await
}

#[tauri::command]
pub async fn delete_record(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
) -> Result<u64, String> {
    ops::crud::delete_record(&state, connection_string, table_name, identifier).await
}

#[tauri::command]
pub async fn preview_batch_changes(
    state: State<'_, AppState>,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: String,
) -> Result<ChangeImpactPreview, String> {
    ops::crud::preview_batch_changes(&state, connection_string, changes, operation_id).await
}

#[tauri::command]
pub fn cancel_change_operation(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<(), String> {
    ops::crud::cancel_change_operation(&state, operation_id)
}

#[tauri::command]
pub async fn apply_batch_changes(
    state: State<'_, AppState>,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: Option<String>,
) -> Result<u64, String> {
    ops::crud::apply_batch_changes(&state, connection_string, changes, operation_id).await
}
