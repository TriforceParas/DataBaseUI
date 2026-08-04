use crate::commands::logging::{record_event_internal, StructuredEventInput};
use crate::db::{AppState, WindowError};
use tauri::{Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use uuid::Uuid;

#[tauri::command]
pub async fn report_frontend_error(
    state: State<'_, AppState>,
    correlation_id: String,
) -> Result<(), String> {
    record_event_internal(
        &state.db,
        StructuredEventInput {
            correlation_id,
            level: "error".into(),
            event: "application.error".into(),
            component: "frontend".into(),
            outcome: "error".into(),
            duration_ms: None,
            rows_affected: None,
            error_code: Some("unknown".into()),
        },
    )
    .await?;
    Ok(())
}

#[tauri::command]
pub async fn open_error_window<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    title: String,
    message: String,
) -> Result<(), String> {
    if title.is_empty() || title.len() > 256 || message.len() > 64 * 1024 {
        return Err("Invalid error message".to_string());
    }
    let label = format!("error-{}", Uuid::new_v4());
    state.store_window_error(label.clone(), title, message);
    let result = WebviewWindowBuilder::new(
        &app,
        &label,
        WebviewUrl::App("index.html?window=error".into()),
    )
    .title("Application Error")
    .inner_size(450.0, 300.0)
    .resizable(false)
    .always_on_top(true)
    .center()
    .build();
    if let Err(error) = result {
        let _ = state.take_window_error(&label);
        return Err(error.to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn take_window_error(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<WindowError>, String> {
    Ok(state.take_window_error(window.label()))
}

#[tauri::command]
pub async fn open_connection_window<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    connection_id: i64,
    username: Option<String>,
    password: Option<String>,
) -> Result<(), String> {
    if connection_id <= 0 {
        return Err("Invalid connection ID".to_string());
    }
    if username.as_deref().is_some_and(|value| value.len() > 256)
        || password
            .as_deref()
            .is_some_and(|value| value.len() > 64 * 1024)
        || username.is_some() != password.is_some()
    {
        return Err("Invalid manual credentials".to_string());
    }
    // Use timestamp to generate unique window labels, allowing multiple windows per connection
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = format!("workspace-{}-{}", connection_id, timestamp);

    let url = format!("index.html?connection_id={}", connection_id);
    if let (Some(u), Some(p)) = (username, password) {
        state.store_manual_credentials(label.clone(), u, p);
    }

    let build_result = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(url.into()))
        .title("Connection")
        .inner_size(1200.0, 800.0)
        .min_inner_size(1000.0, 700.0)
        .decorations(false)
        .maximized(true)
        .build();

    if let Err(error) = build_result {
        let _ = state.take_manual_credentials(&label);
        return Err(error.to_string());
    }

    Ok(())
}

#[tauri::command]
pub async fn open_loading_window<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<(), String> {
    let label = "loading-window";
    let url = "index.html?mode=loading";

    if let Some(win) = app.get_webview_window(label) {
        let _ = win.set_focus();
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(&app, label, WebviewUrl::App(url.into()))
        .title("Processing")
        .inner_size(400.0, 250.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .center()
        .resizable(false);

    win.build().map_err(|e: tauri::Error| e.to_string())?;

    Ok(())
}

#[tauri::command]
pub async fn close_loading_window<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("loading-window") {
        win.close().map_err(|e: tauri::Error| e.to_string())?;
    }
    Ok(())
}
