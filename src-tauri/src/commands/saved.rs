use crate::db::AppState;
use crate::models::{SavedFunction, SavedQuery};
use sqlx::{Pool, Sqlite};
use tauri::State;

const MAX_SAVED_SQL_BYTES: usize = 5 * 1024 * 1024;

fn validate_saved_item(name: &str, content: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > 256 {
        return Err("Saved item name must be between 1 and 256 characters".to_string());
    }
    if content.len() > MAX_SAVED_SQL_BYTES {
        return Err("Saved SQL exceeds the 5 MiB safety limit".to_string());
    }
    Ok(())
}

// Helper for saving items (query or function)
async fn insert_saved_item(
    db: &Pool<Sqlite>,
    table: &str,
    content_col: &str,
    name: &str,
    content: &str,
    connection_id: i64,
    database_name: Option<&str>,
) -> Result<i64, String> {
    validate_saved_item(name, content)?;
    if connection_id <= 0 {
        return Err("Invalid connection ID".to_string());
    }
    let sql = format!(
        "INSERT INTO {} (name, {}, connection_id, database_name) VALUES (?, ?, ?, ?)",
        table, content_col
    );
    let result = sqlx::query(&sql)
        .bind(name)
        .bind(content)
        .bind(connection_id)
        .bind(database_name)
        .execute(db)
        .await
        .map_err(|e| format!("Failed to save to {}: {}", table, e))?;
    Ok(result.last_insert_rowid())
}

// Helper for deleting items
async fn delete_saved_item(db: &Pool<Sqlite>, table: &str, id: i64) -> Result<(), String> {
    let sql = format!("DELETE FROM {} WHERE id = ?", table);
    sqlx::query(&sql)
        .bind(id)
        .execute(db)
        .await
        .map_err(|e| format!("Failed to delete from {}: {}", table, e))?;
    Ok(())
}

// Helper for updating saved items
async fn update_saved_item(
    db: &Pool<Sqlite>,
    table: &str,
    content_col: &str,
    id: i64,
    name: &str,
    content: &str,
) -> Result<(), String> {
    validate_saved_item(name, content)?;
    let sql = format!(
        "UPDATE {} SET name = ?, {} = ? WHERE id = ?",
        table, content_col
    );
    sqlx::query(&sql)
        .bind(name)
        .bind(content)
        .bind(id)
        .execute(db)
        .await
        .map_err(|e| format!("Failed to update {}: {}", table, e))?;
    Ok(())
}

#[tauri::command]
pub async fn save_query(
    state: State<'_, AppState>,
    name: String,
    query: String,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<i64, String> {
    insert_saved_item(
        &state.db,
        "saved_queries",
        "query",
        &name,
        &query,
        connection_id,
        database_name.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn list_queries(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<Vec<SavedQuery>, String> {
    sqlx::query_as::<_, SavedQuery>(
        "SELECT id, name, query, connection_id, database_name, datetime(created_at) as created_at FROM saved_queries WHERE connection_id = ? AND (database_name = ? OR (database_name IS NULL AND ? IS NULL)) ORDER BY created_at DESC",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&database_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| format!("Failed to list queries: {}", e))
}

#[tauri::command]
pub async fn delete_query(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    delete_saved_item(&state.db, "saved_queries", id).await
}

#[tauri::command]
pub async fn update_query(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    query: String,
) -> Result<(), String> {
    update_saved_item(&state.db, "saved_queries", "query", id, &name, &query).await
}

#[tauri::command]
pub async fn save_function(
    state: State<'_, AppState>,
    name: String,
    function_body: String,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<i64, String> {
    insert_saved_item(
        &state.db,
        "saved_functions",
        "function_body",
        &name,
        &function_body,
        connection_id,
        database_name.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn list_functions(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: Option<String>,
) -> Result<Vec<SavedFunction>, String> {
    sqlx::query_as::<_, SavedFunction>(
        "SELECT id, name, function_body, connection_id, database_name, datetime(created_at) as created_at FROM saved_functions WHERE connection_id = ? AND (database_name = ? OR (database_name IS NULL AND ? IS NULL)) ORDER BY created_at DESC",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&database_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| format!("Failed to list functions: {}", e))
}

#[tauri::command]
pub async fn delete_function(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    delete_saved_item(&state.db, "saved_functions", id).await
}

#[tauri::command]
pub async fn update_function(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    function_body: String,
) -> Result<(), String> {
    update_saved_item(
        &state.db,
        "saved_functions",
        "function_body",
        id,
        &name,
        &function_body,
    )
    .await
}
