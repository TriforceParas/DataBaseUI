use crate::db::AppState;
use crate::models::TlsCertificate;
use dbplus_core::ops;
use tauri::State;

#[tauri::command]
pub async fn save_tls_certificate(
    state: State<'_, AppState>,
    name: String,
    ca_certificate: Option<String>,
    client_certificate: Option<String>,
    client_key: Option<String>,
) -> Result<String, String> {
    ops::tls::save_tls_certificate(&state, name, ca_certificate, client_certificate, client_key)
        .await
}

#[tauri::command]
pub async fn list_tls_certificates(
    state: State<'_, AppState>,
) -> Result<Vec<TlsCertificate>, String> {
    ops::tls::list_tls_certificates(&state).await
}

#[tauri::command]
pub async fn delete_tls_certificate(state: State<'_, AppState>, id: String) -> Result<(), String> {
    ops::tls::delete_tls_certificate(&state, id).await
}
