use crate::db::{AppState, PoolWrapper};
use crate::models::{TableTag, Tag};
use crate::utils::escape_identifier;
use serde::{Deserialize, Serialize};
use sqlx::Row;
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

    // 3. Fetch Tables
    let mut all_tables: Vec<String> = match &pool {
        PoolWrapper::Sqlite(p) => {
             sqlx::query("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
                 .fetch_all(p).await.map_err(|e: sqlx::Error| e.to_string())?
                 .iter().map(|r: &sqlx::sqlite::SqliteRow| r.get::<String, _>(0)).collect()
        },
        PoolWrapper::Mysql(p) => {
             let q = if let Some(db) = &effective_db_name {
                 format!("SHOW TABLES FROM {}", escape_identifier(db, "mysql"))
             } else {
                 "SHOW TABLES".to_string()
             };

             match sqlx::query(&q).fetch_all(p).await {
                 Ok(rows) => rows.iter().map(|r: &sqlx::mysql::MySqlRow| r.get::<String, _>(0)).collect(),
                 Err(e) => {
                     let err_msg = e.to_string();
                     if err_msg.contains("1046") || err_msg.contains("No database selected") {
                         vec![]
                     } else {
                         println!("[Sidebar] Failed to fetch MySQL tables (Query: {}): {}", q, e);
                         vec![]
                     }
                 }
             }
        },
        PoolWrapper::Postgres(p) => {
             // Fetch Tables for Postgres
             let q = "SELECT table_name::TEXT FROM information_schema.tables WHERE table_schema = 'public'";
             match sqlx::query(q).fetch_all(p).await {
                  Ok(rows) => rows.iter().map(|r: &sqlx::postgres::PgRow| r.get::<String, _>(0)).collect(),
                  Err(e) => {
                      println!("[Sidebar] Failed to fetch Postgres tables: {}", e);
                      vec![]
                  }
             }
        },
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let tables = match client
                .simple_query("SELECT TABLE_NAME FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME")
                .await
            {
                Ok(stream) => match stream.into_first_result().await {
                    Ok(rows) => rows
                        .iter()
                        .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                        .collect(),
                    Err(_) => vec![],
                },
                Err(_) => vec![],
            };
            tables
        },
        PoolWrapper::Oracle(connection) => {
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let rows = connection
                    .query_as::<String>("SELECT TABLE_NAME FROM USER_TABLES ORDER BY TABLE_NAME", &[])
                    .map_err(|_| "Failed to fetch Oracle tables".to_string())?;
                rows.map(|row| row.map_err(|_| "Failed to read an Oracle table name".to_string()))
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| "Oracle table discovery worker failed".to_string())??
        }
    };

    // 4. Filter Tables
    if let Some(q) = &search_query {
        if !q.is_empty() {
            let q_lower = q.to_lowercase();
            all_tables.retain(|t: &String| t.to_lowercase().contains(&q_lower));
        }
    }

    // 5. Fetch Databases
    let databases = match &pool {
        PoolWrapper::Mysql(p) => match sqlx::query("SHOW DATABASES").fetch_all(p).await {
            Ok(rows) => {
                let db_list: Vec<String> = rows
                    .iter()
                    .map(|r: &sqlx::mysql::MySqlRow| r.get::<String, _>(0))
                    .filter(|d: &String| {
                        !["information_schema", "mysql", "performance_schema", "sys"]
                            .contains(&d.as_str())
                    })
                    .collect();
                println!("[Sidebar] Found {} MySQL databases", db_list.len());
                db_list
            }
            Err(e) => {
                println!("[Sidebar] Failed to fetch MySQL databases: {}", e);
                vec![]
            }
        },
        PoolWrapper::Postgres(p) => {
            match sqlx::query("SELECT datname::TEXT FROM pg_database WHERE datistemplate = false")
                .fetch_all(p)
                .await
            {
                Ok(rows) => {
                    let db_list: Vec<String> = rows
                        .iter()
                        .map(|r: &sqlx::postgres::PgRow| r.get::<String, _>(0))
                        .collect();
                    println!("[Sidebar] Found {} Postgres databases", db_list.len());
                    db_list
                }
                Err(e) => {
                    println!("[Sidebar] Failed to fetch Postgres databases: {}", e);
                    vec![]
                }
            }
        }
        PoolWrapper::Sqlite(_) => {
            // For SQLite, the "database" is the file name itself (host)
            vec![host.clone()]
        }
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let databases = match client
                .simple_query("SELECT name FROM sys.databases WHERE database_id > 4 ORDER BY name")
                .await
            {
                Ok(stream) => match stream.into_first_result().await {
                    Ok(rows) => rows
                        .iter()
                        .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                        .collect(),
                    Err(_) => vec![],
                },
                Err(_) => vec![],
            };
            databases
        }
        PoolWrapper::Oracle(_) => effective_db_name.clone().into_iter().collect(),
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
