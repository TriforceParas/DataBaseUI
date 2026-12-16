use crate::db::AppState;
use crate::models::{TableTag, Tag};
use crate::{CoreError, CoreResult};

pub fn validate_tag(name: &str, color: &str) -> CoreResult<()> {
    let valid_color = color.len() == 7
        && color.starts_with('#')
        && color[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit());
    if name.trim().is_empty()
        || name.len() > 128
        || name.chars().any(char::is_control)
        || !valid_color
    {
        return Err(CoreError::invalid("Invalid tag name or color"));
    }
    Ok(())
}

pub async fn create_tag(
    state: &AppState,
    name: String,
    color: String,
    connection_id: Option<i64>,
    database_name: Option<String>,
) -> CoreResult<i64> {
    validate_tag(&name, &color)?;
    let result = sqlx::query(
        "INSERT INTO tags (name, color, connection_id, database_name) VALUES (?, ?, ?, ?)",
    )
    .bind(name)
    .bind(color)
    .bind(connection_id)
    .bind(database_name)
    .execute(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to create tag"))?;
    Ok(result.last_insert_rowid())
}

pub async fn update_tag(state: &AppState, id: i64, name: String, color: String) -> CoreResult<()> {
    validate_tag(&name, &color)?;
    sqlx::query("UPDATE tags SET name = ?, color = ? WHERE id = ?")
        .bind(name)
        .bind(color)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to update tag"))?;
    Ok(())
}

pub async fn delete_tag(state: &AppState, id: i64) -> CoreResult<()> {
    // First, remove all table_tags associations
    sqlx::query("DELETE FROM table_tags WHERE tag_id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to remove tag associations"))?;

    // Then delete the tag itself
    sqlx::query("DELETE FROM tags WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to delete tag"))?;
    Ok(())
}

pub async fn get_tags(
    state: &AppState,
    connection_id: Option<i64>,
    database_name: Option<String>,
) -> CoreResult<Vec<Tag>> {
    // Show only tags that exactly match the connection_id AND database_name
    // No fallback to NULL - tags are strictly per-database per-connection
    let query_str = "SELECT id, name, color, connection_id, database_name FROM tags
        WHERE connection_id = ? AND database_name = ?
        ORDER BY name ASC";

    sqlx::query_as::<_, Tag>(crate::db::dynamic_sql(query_str))
        .bind(connection_id)
        .bind(&database_name)
        .fetch_all(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to fetch tags"))
}

pub async fn assign_tag(
    state: &AppState,
    connection_id: i64,
    table_name: String,
    database_name: String,
    tag_id: i64,
) -> CoreResult<()> {
    // Check if tag exists
    let _ = sqlx::query("SELECT id FROM tags WHERE id = ?")
        .bind(tag_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| CoreError::not_found("Tag not found"))?;

    sqlx::query(
        "INSERT INTO table_tags (connection_id, table_name, database_name, tag_id) VALUES (?, ?, ?, ?)
         ON CONFLICT(table_name, connection_id, database_name, tag_id) DO NOTHING",
    )
    .bind(connection_id)
    .bind(table_name)
    .bind(database_name)
    .bind(tag_id)
    .execute(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to assign tag"))?;
    Ok(())
}

pub async fn remove_tag_from_table(
    state: &AppState,
    connection_id: i64,
    table_name: String,
    database_name: String,
    tag_id: i64,
) -> CoreResult<()> {
    sqlx::query(
        "DELETE FROM table_tags WHERE connection_id = ? AND table_name = ? AND database_name = ? AND tag_id = ?",
    )
    .bind(connection_id)
    .bind(table_name)
    .bind(database_name)
    .bind(tag_id)
    .execute(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to remove tag"))?;
    Ok(())
}

pub async fn get_table_tags(
    state: &AppState,
    connection_id: i64,
    database_name: String,
) -> CoreResult<Vec<TableTag>> {
    sqlx::query_as::<_, TableTag>(
        "SELECT tag_id, table_name, connection_id, database_name FROM table_tags WHERE connection_id = ? AND database_name = ?",
    )
    .bind(connection_id)
    .bind(database_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to fetch table tags"))
}
