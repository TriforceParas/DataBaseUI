use crate::db::AppState;
use crate::models::SavedQuery;
use crate::{CoreError, CoreResult};
use sqlx::{Pool, Sqlite};

pub const MAX_SAVED_SQL_BYTES: usize = 5 * 1024 * 1024;

pub fn validate_saved_item(name: &str, content: &str) -> CoreResult<()> {
    if name.trim().is_empty() || name.len() > 256 {
        return Err(CoreError::invalid(
            "Saved item name must be between 1 and 256 characters",
        ));
    }
    if content.len() > MAX_SAVED_SQL_BYTES {
        return Err(CoreError::invalid(
            "Saved SQL exceeds the 5 MiB safety limit",
        ));
    }
    Ok(())
}

pub async fn insert_saved_item(
    db: &Pool<Sqlite>,
    table: &str,
    content_col: &str,
    name: &str,
    content: &str,
    connection_id: i64,
    database_name: Option<&str>,
) -> CoreResult<i64> {
    validate_saved_item(name, content)?;
    if connection_id <= 0 {
        return Err(CoreError::invalid("Invalid connection ID"));
    }
    let sql = format!(
        "INSERT INTO {} (name, {}, connection_id, database_name) VALUES (?, ?, ?, ?)",
        table, content_col
    );
    let result = sqlx::query(crate::db::dynamic_sql(&sql))
        .bind(name)
        .bind(content)
        .bind(connection_id)
        .bind(database_name)
        .execute(db)
        .await
        .map_err(|e| CoreError::from(e).context(format!("Failed to save to {}", table)))?;
    Ok(result.last_insert_rowid())
}

pub async fn delete_saved_item(db: &Pool<Sqlite>, table: &str, id: i64) -> CoreResult<()> {
    let sql = format!("DELETE FROM {} WHERE id = ?", table);
    sqlx::query(crate::db::dynamic_sql(&sql))
        .bind(id)
        .execute(db)
        .await
        .map_err(|e| CoreError::from(e).context(format!("Failed to delete from {}", table)))?;
    Ok(())
}

pub async fn update_saved_item(
    db: &Pool<Sqlite>,
    table: &str,
    content_col: &str,
    id: i64,
    name: &str,
    content: &str,
) -> CoreResult<()> {
    validate_saved_item(name, content)?;
    let sql = format!(
        "UPDATE {} SET name = ?, {} = ? WHERE id = ?",
        table, content_col
    );
    sqlx::query(crate::db::dynamic_sql(&sql))
        .bind(name)
        .bind(content)
        .bind(id)
        .execute(db)
        .await
        .map_err(|e| CoreError::from(e).context(format!("Failed to update {}", table)))?;
    Ok(())
}

pub async fn save_query(
    state: &AppState,
    name: String,
    query: String,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<i64> {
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

pub async fn list_queries(
    state: &AppState,
    connection_id: i64,
    database_name: Option<String>,
) -> CoreResult<Vec<SavedQuery>> {
    sqlx::query_as::<_, SavedQuery>(
        "SELECT id, name, query, connection_id, database_name, datetime(created_at) as created_at FROM saved_queries WHERE connection_id = ? AND (database_name = ? OR (database_name IS NULL AND ? IS NULL)) ORDER BY created_at DESC",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&database_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to list queries"))
}

pub async fn delete_query(state: &AppState, id: i64) -> CoreResult<()> {
    delete_saved_item(&state.db, "saved_queries", id).await
}

pub async fn update_query(
    state: &AppState,
    id: i64,
    name: String,
    query: String,
) -> CoreResult<()> {
    update_saved_item(&state.db, "saved_queries", "query", id, &name, &query).await
}
