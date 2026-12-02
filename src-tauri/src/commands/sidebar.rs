use crate::db::{AppState, PoolWrapper};
use crate::models::{TableTag, Tag};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Serialize, Deserialize, Debug)]
pub struct TagGroupView {
    pub tag: Tag,
    pub tables: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct SidebarView {
    pub groups: Vec<TagGroupView>,
    pub untagged: Vec<String>,
    pub databases: Vec<String>, // For connection dropdown
}

#[tauri::command]
pub async fn get_sidebar_view(
    state: State<'_, AppState>,
    connection_string: Option<String>,
    connection_id: Option<i64>,
    database_name: Option<String>,
    search_query: Option<String>,
) -> Result<SidebarView, String> {
    // Retained for IPC compatibility with existing callers; session metadata is authoritative.
    let _ = (&connection_id, &database_name);

    // Renderer processes only receive opaque session IDs. Raw connection strings and
    // vault credentials never cross the IPC boundary.
    let session_id = connection_string
        .as_deref()
        .filter(|value| value.starts_with("session:"))
        .ok_or("An active database session is required")?;
    let session = state
        .sessions
        .get_session(session_id)
        .ok_or("Database session not found or expired")?;
    let (pool, target_conn_id, effective_db_name) =
        (session.pool, session.connection_id, session.database_name);

    // 2. Fetch Host for Scoping (needed for SQLite fallback and Tags logic)
    // Even if we have pool, we need 'host' to match legacy behavior for SQLite db_scope
    // Fetch from connections table using target_conn_id
    let host: String = if target_conn_id > 0 {
        sqlx::query_scalar("SELECT host FROM connections WHERE id = ?")
            .bind(target_conn_id)
            .fetch_one(&state.db)
            .await
            .unwrap_or_else(|_| "localhost".to_string())
    } else {
        "localhost".to_string()
    };

    // 3. Fetch Tables. The sidebar stays usable when discovery fails, so log and show none.
    let mut all_tables = crate::catalog::list_tables(&pool, effective_db_name.as_deref())
        .await
        .unwrap_or_else(|error| {
            log::warn!("Sidebar table discovery failed: {}", error_category(&error));
            Vec::new()
        });

    // 4. Filter Tables
    if let Some(q) = &search_query {
        if !q.is_empty() {
            let q_lower = q.to_lowercase();
            all_tables.retain(|t: &String| t.to_lowercase().contains(&q_lower));
        }
    }

    // 5. Fetch Databases
    let databases = match &pool {
        // The SQLite "database" is the file itself, which is also the tag scope.
        PoolWrapper::Sqlite(_) => vec![host.clone()],
        PoolWrapper::Oracle(_) => effective_db_name.clone().into_iter().collect(),
        _ => crate::catalog::list_databases(&pool)
            .await
            .unwrap_or_else(|error| {
                log::warn!(
                    "Sidebar database discovery failed: {}",
                    error_category(&error)
                );
                Vec::new()
            }),
    };

    // 6. Fetch Tags & TableTags
    let db_scope = effective_db_name.clone().unwrap_or(host.clone());

    let tags: Vec<Tag> = sqlx::query_as("SELECT id, name, color, connection_id, database_name FROM tags WHERE connection_id = ? AND database_name = ? ORDER BY name")
        .bind(target_conn_id)
        .bind(&db_scope)
        .fetch_all(&state.db)
        .await
        .map_err(|e| e.to_string())?;

    let table_tags: Vec<TableTag> = sqlx::query_as("SELECT tag_id, table_name, connection_id, database_name FROM table_tags WHERE connection_id = ? AND database_name = ?")
        .bind(target_conn_id)
        .bind(&db_scope)
        .fetch_all(&state.db)
        .await
        .map_err(|e| e.to_string())?;

    // 7. Build View
    let mut groups: Vec<TagGroupView> = Vec::new();
    let mut assigned_tables = std::collections::HashSet::new();

    for tag in tags {
        let mut tables_in_tag: Vec<String> = table_tags
            .iter()
            .filter(|tt| tt.tag_id == tag.id)
            .map(|tt| tt.table_name.clone())
            .collect();

        tables_in_tag.retain(|t| all_tables.contains(t));
        tables_in_tag.sort();

        for t in &tables_in_tag {
            assigned_tables.insert(t.clone());
        }

        groups.push(TagGroupView {
            tag,
            tables: tables_in_tag,
        });
    }

    let mut untagged: Vec<String> = all_tables
        .into_iter()
        .filter(|t| !assigned_tables.contains(t))
        .collect();

    untagged.sort();

    Ok(SidebarView {
        groups,
        untagged,
        databases,
    })
}

/// Only the leading, fixed part of an error is logged: driver messages can quote SQL or object names.
fn error_category(error: &str) -> &str {
    error.split(':').next().unwrap_or("error")
}
