use crate::db::{AppState, PoolWrapper};
use crate::models::{ColumnSchema, QueryResult};
use crate::utils::{escape_identifier, split_sql_statements};
use futures_util::{StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use sqlx::{Column, Row, TypeInfo};
use tauri::{self, State};

// Filter types for get_table_data command
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterCondition {
    pub id: String,
    pub enabled: bool,
    pub column: String,
    pub operator: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SortState {
    pub column: String,
    pub direction: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct TableDataResponse {
    pub data: QueryResult,
    pub total_count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInput {
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
    pub on_delete: String,
    pub on_update: String,
}

const MAX_SCHEMA_IMPORT_FILES: usize = 1_000;
const MAX_SCHEMA_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_QUERY_BYTES: usize = 5 * 1024 * 1024;
const MAX_QUERY_STATEMENTS: usize = 100;
const MAX_QUERY_RESULT_ROWS: usize = 10_000;

fn safe_export_filename(table_name: &str, index: usize) -> String {
    let sanitized: String = table_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    let name = if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        "table".to_string()
    } else {
        sanitized
    };
    format!("{index:04}_{name}.sql")
}

#[tauri::command]
pub async fn export_schema(
    state: State<'_, AppState>,
    window: tauri::Window,
    connection_string: String,
    directory_path: String,
) -> Result<String, String> {
    use std::fs;
    use std::path::Path;

    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let db_type = match pool {
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
        PoolWrapper::Sqlite(_) => "sqlite",
    };

    let tables = get_tables(state.clone(), connection_string.clone()).await?;

    let dir = Path::new(&directory_path)
        .canonicalize()
        .map_err(|_| "The export directory does not exist or cannot be accessed".to_string())?;
    if !dir.is_dir() {
        return Err("The export destination must be a directory".to_string());
    }
    let filesystem_scope = {
        use tauri_plugin_fs::FsExt;
        window.fs_scope()
    };
    if !filesystem_scope.is_allowed(&dir) {
        return Err("Select the export directory with the system folder picker first".to_string());
    }

    let mut log = String::new();
    let mut success_count = 0;

    for (index, table) in tables.into_iter().enumerate() {
        match get_table_schema(state.clone(), connection_string.clone(), table.clone()).await {
            Ok(cols) => {
                let sql = generate_create_table_sql(&table, &cols, &[], db_type)?;
                let file_path = dir.join(safe_export_filename(&table, index));
                if !filesystem_scope.is_allowed(&file_path) {
                    log.push_str(&format!("Skipped unapproved destination for {}\n", table));
                    continue;
                }
                if file_path.exists()
                    && file_path
                        .symlink_metadata()
                        .map(|metadata| metadata.file_type().is_symlink())
                        .unwrap_or(true)
                {
                    log.push_str(&format!("Skipped unsafe destination for {}\n", table));
                    continue;
                }
                match fs::write(&file_path, sql) {
                    Ok(_) => {
                        success_count += 1;
                        log.push_str(&format!("Exported {}\n", table));
                    }
                    Err(e) => log.push_str(&format!("Failed to write {}: {}\n", table, e)),
                }
            }
            Err(e) => log.push_str(&format!("Failed to get schema for {}: {}\n", table, e)),
        }
    }

    log.push_str(&format!(
        "Export compeleted. {} tables exported.",
        success_count
    ));
    Ok(log)
}

#[tauri::command]
pub async fn import_schema(
    state: State<'_, AppState>,
    window: tauri::Window,
    connection_string: String,
    directory_path: String,
) -> Result<String, String> {
    use std::fs;
    use std::path::Path;

    let dir = Path::new(&directory_path)
        .canonicalize()
        .map_err(|_| "The import directory does not exist or cannot be accessed".to_string())?;
    if !dir.is_dir() {
        return Err("The import source must be a directory".to_string());
    }
    let filesystem_scope = {
        use tauri_plugin_fs::FsExt;
        window.fs_scope()
    };
    if !filesystem_scope.is_allowed(&dir) {
        return Err("Select the import directory with the system folder picker first".to_string());
    }

    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let entries = fs::read_dir(dir).map_err(|e| format!("Failed to read directory: {}", e))?;
    let mut log = String::new();
    let mut success_count = 0;
    let mut error_count = 0;

    for (entry_index, entry) in entries.enumerate() {
        if entry_index >= MAX_SCHEMA_IMPORT_FILES {
            return Err(format!(
                "Import is limited to {} schema files",
                MAX_SCHEMA_IMPORT_FILES
            ));
        }
        if let Ok(entry) = entry {
            let path = entry.path();
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            if file_type.is_file()
                && !file_type.is_symlink()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
            {
                if !filesystem_scope.is_allowed(&path) {
                    error_count += 1;
                    log.push_str(&format!(
                        "Skipped unapproved file {}\n",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    continue;
                }
                let metadata = entry.metadata().map_err(|e| e.to_string())?;
                if metadata.len() > MAX_SCHEMA_FILE_BYTES {
                    error_count += 1;
                    log.push_str(&format!(
                        "Skipped {} because it exceeds the 10 MiB safety limit\n",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    continue;
                }
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                match fs::read_to_string(&path) {
                    Ok(sql) => {
                        // match pool to execute
                        let mut file_error = false;
                        match pool {
                            PoolWrapper::Mysql(ref p) => {
                                let stmts = split_sql_statements(&sql, true);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) = sqlx::query(&stmt).execute(p).await {
                                        log.push_str(&format!("Error in {}: {}\n", filename, e));
                                        file_error = true;
                                        break;
                                    }
                                }
                            }
                            PoolWrapper::Postgres(ref p) => {
                                let stmts = split_sql_statements(&sql, false);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) = sqlx::query(&stmt).execute(p).await {
                                        log.push_str(&format!("Error in {}: {}\n", filename, e));
                                        file_error = true;
                                        break;
                                    }
                                }
                            }
                            PoolWrapper::Sqlite(ref p) => {
                                let stmts = split_sql_statements(&sql, false);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) = sqlx::query(&stmt).execute(p).await {
                                        log.push_str(&format!("Error in {}: {}\n", filename, e));
                                        file_error = true;
                                        break;
                                    }
                                }
                            }
                        }

                        if !file_error {
                            success_count += 1;
                            log.push_str(&format!("Imported {}\n", filename));
                        } else {
                            error_count += 1;
                        }
                    }
                    Err(e) => {
                        log.push_str(&format!("Failed to read {}: {}\n", filename, e));
                        error_count += 1;
                    }
                }
            }
        }
    }

    log.push_str(&format!(
        "Import completed. {} success, {} errors.",
        success_count, error_count
    ));
    Ok(log)
}

// Macro for MySQL and Postgres (supports rust_decimal)
macro_rules! process_rows_with_decimal {
    ($rows:expr) => {{
        if $rows.is_empty() {
            QueryResult {
                columns: vec![],
                rows: vec![],
            }
        } else {
            let columns: Vec<String> = $rows[0]
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect();

            let mut result_rows = Vec::new();

            for row in $rows {
                let mut result_row = Vec::new();
                for i in 0..columns.len() {
                    let val_str = if let Ok(v) = row.try_get::<String, _>(i) {
                        v
                    } else if let Ok(v) = row.try_get::<i64, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<i32, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<f64, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<bool, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::NaiveDate, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::NaiveDateTime, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::DateTime<chrono::Utc>, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<rust_decimal::Decimal, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<Vec<u8>, _>(i) {
                        String::from_utf8(v.clone())
                            .unwrap_or_else(|_| format!("<BINARY {} bytes>", v.len()))
                    } else {
                        match row.try_get::<Option<String>, _>(i) {
                            Ok(None) => "NULL".to_string(),
                            Err(_e) => {
                                let type_name = row.column(i).type_info().name();
                                format!("ERR[{}]", type_name)
                            }
                            Ok(Some(s)) => s,
                        }
                    };
                    result_row.push(val_str);
                }
                result_rows.push(result_row);
            }

            QueryResult {
                columns,
                rows: result_rows,
            }
        }
    }};
}

macro_rules! process_rows_sqlite {
    ($rows:expr) => {{
        if $rows.is_empty() {
            QueryResult {
                columns: vec![],
                rows: vec![],
            }
        } else {
            let columns: Vec<String> = $rows[0]
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect();

            let mut result_rows = Vec::new();

            for row in $rows {
                let mut result_row = Vec::new();
                for i in 0..columns.len() {
                    let val_str = if let Ok(v) = row.try_get::<String, _>(i) {
                        v
                    } else if let Ok(v) = row.try_get::<i64, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<i32, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<f64, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<bool, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::NaiveDate, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::NaiveDateTime, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<chrono::DateTime<chrono::Utc>, _>(i) {
                        v.to_string()
                    } else if let Ok(v) = row.try_get::<Vec<u8>, _>(i) {
                        String::from_utf8(v.clone())
                            .unwrap_or_else(|_| format!("<BINARY {} bytes>", v.len()))
                    } else {
                        match row.try_get::<Option<String>, _>(i) {
                            Ok(None) => "NULL".to_string(),
                            Err(_e) => {
                                let type_name = row.column(i).type_info().name();
                                format!("ERR[{}]", type_name)
                            }
                            Ok(Some(s)) => s,
                        }
                    };
                    result_row.push(val_str);
                }
                result_rows.push(result_row);
            }

            QueryResult {
                columns,
                rows: result_rows,
            }
        }
    }};
}

#[tauri::command]
pub async fn execute_query(
    state: State<'_, AppState>,
    connection_string: String,
    query: String,
) -> Result<Vec<QueryResult>, String> {
    if query.trim().is_empty() {
        return Err("Query cannot be empty".to_string());
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err("Query exceeds the 5 MiB safety limit".to_string());
    }
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let stmts = split_sql_statements(&query, true);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let mut results = Vec::new();

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(MAX_QUERY_RESULT_ROWS + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| "Query timed out after 120 seconds".to_string())?
                .map_err(|e| format!("Query failed: {}", e))?;
                if rows.len() > MAX_QUERY_RESULT_ROWS {
                    return Err("Query result exceeds the 10,000-row safety limit".to_string());
                }

                let res = process_rows_with_decimal!(rows);
                results.push(res);
            }
            Ok(results)
        }
        PoolWrapper::Postgres(p) => {
            let stmts = split_sql_statements(&query, false);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let mut results = Vec::new();

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(MAX_QUERY_RESULT_ROWS + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| "Query timed out after 120 seconds".to_string())?
                .map_err(|e| format!("Query failed: {}", e))?;
                if rows.len() > MAX_QUERY_RESULT_ROWS {
                    return Err("Query result exceeds the 10,000-row safety limit".to_string());
                }

                let res = process_rows_with_decimal!(rows);
                results.push(res);
            }
            Ok(results)
        }
        PoolWrapper::Sqlite(p) => {
            let stmts = split_sql_statements(&query, false);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let mut results = Vec::new();

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(MAX_QUERY_RESULT_ROWS + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| "Query timed out after 120 seconds".to_string())?
                .map_err(|e| format!("Query failed: {}", e))?;
                if rows.len() > MAX_QUERY_RESULT_ROWS {
                    return Err("Query result exceeds the 10,000-row safety limit".to_string());
                }

                let res = process_rows_sqlite!(rows);
                results.push(res);
            }
            Ok(results)
        }
    }
}

#[tauri::command]
pub async fn get_columns(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<String>, String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!(
                "SHOW COLUMNS FROM {}",
                escape_identifier(&table_name, "mysql")
            );
            let rows = sqlx::query(&query)
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch columns: {}", e))?;
            let columns: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(columns)
        }
        PoolWrapper::Postgres(p) => {
            let query = "SELECT column_name::TEXT FROM information_schema.columns WHERE table_name = $1 AND table_schema = 'public'";
            let rows = sqlx::query(query)
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch columns: {}", e))?;
            let columns: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(columns)
        }
        PoolWrapper::Sqlite(p) => {
            let query = format!(
                "PRAGMA table_info({})",
                escape_identifier(&table_name, "sqlite")
            );
            let rows = sqlx::query(&query)
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch columns: {}", e))?;
            // PRAGMA table_info returns: cid, name, type, notnull, dflt_value, pk at indices 0,1,2,3,4,5
            // name is index 1
            let columns: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(1).unwrap_or_default())
                .collect();
            Ok(columns)
        }
    }
}

#[tauri::command]
pub async fn get_tables(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let rows = sqlx::query("SHOW TABLES")
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch tables: {}", e))?;
            let tables: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(tables)
        }
        PoolWrapper::Postgres(p) => {
            // Added ::TEXT cast to fix PostgreSQL type issue
            let rows = sqlx::query("SELECT table_name::TEXT FROM information_schema.tables WHERE table_schema = 'public'")
                 .fetch_all(&p).await.map_err(|e| format!("Failed to fetch tables: {}", e))?;
            let tables: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(tables)
        }
        PoolWrapper::Sqlite(p) => {
            let rows = sqlx::query("SELECT name FROM sqlite_master WHERE type='table'")
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch tables: {}", e))?;
            let tables: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(tables)
        }
    }
}

fn parse_sqlite_schema_row(row: &sqlx::sqlite::SqliteRow) -> ColumnSchema {
    ColumnSchema {
        name: row.try_get::<String, _>(1).unwrap_or_default(),
        type_name: row.try_get::<String, _>(2).unwrap_or_default(),
        is_nullable: row.try_get::<i32, _>(3).unwrap_or(0) == 0,
        is_primary_key: row.try_get::<i32, _>(5).unwrap_or(0) == 1,
        is_auto_increment: false,
        is_unique: false,
        default_value: row.try_get::<Option<String>, _>(4).ok().flatten(),
        foreign_key: None,
    }
}

#[tauri::command]
pub async fn get_table_schema(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<ColumnSchema>, String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Postgres(p) => {
            let query = "SELECT
                c.column_name::TEXT,
                CASE
                    WHEN c.data_type = 'character varying' AND c.character_maximum_length IS NOT NULL
                        THEN 'varchar(' || c.character_maximum_length || ')'
                    WHEN c.data_type = 'character varying'
                        THEN 'varchar'
                    WHEN c.data_type = 'character' AND c.character_maximum_length IS NOT NULL
                        THEN 'char(' || c.character_maximum_length || ')'
                    WHEN c.data_type = 'character'
                        THEN 'char'
                    WHEN c.data_type = 'numeric' AND c.numeric_precision IS NOT NULL
                        THEN 'numeric(' || c.numeric_precision || ',' || COALESCE(c.numeric_scale, 0) || ')'
                    WHEN c.data_type = 'decimal' AND c.numeric_precision IS NOT NULL
                        THEN 'decimal(' || c.numeric_precision || ',' || COALESCE(c.numeric_scale, 0) || ')'
                    ELSE c.data_type
                END as data_type,
                c.is_nullable,
                c.column_default,
                CASE WHEN tc.constraint_type = 'PRIMARY KEY' THEN 'PRI' ELSE '' END as column_key,
                CASE WHEN c.column_default LIKE 'nextval%%' THEN 'auto_increment' ELSE '' END as extra,
                ccu.table_name::TEXT AS referenced_table,
                ccu.column_name::TEXT AS referenced_column
            FROM
                information_schema.columns c
            LEFT JOIN
                information_schema.key_column_usage kcu ON c.table_name = kcu.table_name AND c.column_name = kcu.column_name AND c.table_schema = kcu.table_schema
            LEFT JOIN
                information_schema.table_constraints tc ON kcu.constraint_name = tc.constraint_name AND kcu.table_schema = tc.table_schema
            LEFT JOIN
                information_schema.constraint_column_usage ccu ON tc.constraint_name = ccu.constraint_name AND tc.table_schema = ccu.table_schema AND tc.constraint_type = 'FOREIGN KEY'
            WHERE
                c.table_name = $1 AND c.table_schema = 'public'
            ORDER BY
                c.ordinal_position";

            let rows = sqlx::query(query)
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(|e| e.to_string())?;

            let schema: Vec<ColumnSchema> = rows
                .iter()
                .map(|row| {
                    let is_nullable_str: String = row.try_get(2).unwrap_or_default();
                    let col_key: String = row.try_get(4).unwrap_or_default();
                    let user_default: Option<String> = row.try_get(3).ok();
                    let extra: String = row.try_get(5).unwrap_or_default();
                    let ref_table: Option<String> = row.try_get(6).ok();
                    let ref_col: Option<String> = row.try_get(7).ok();

                    let foreign_key = if let (Some(t), Some(c)) = (ref_table, ref_col) {
                        if !t.is_empty() && !c.is_empty() {
                            Some(crate::models::ForeignKey {
                                referenced_table: t,
                                referenced_column: c,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    ColumnSchema {
                        name: row.try_get(0).unwrap_or_default(),
                        type_name: row.try_get(1).unwrap_or_default(),
                        is_nullable: is_nullable_str == "YES",
                        is_primary_key: col_key == "PRI" || col_key == "PRIMARY KEY",
                        is_auto_increment: extra.contains("auto_increment")
                            || extra.contains("nextval"),
                        is_unique: col_key == "UNI" || col_key == "UNIQUE",
                        default_value: user_default,
                        foreign_key,
                    }
                })
                .collect();
            Ok(schema)
        }
        PoolWrapper::Mysql(p) => {
            let query = "SELECT
                c.COLUMN_NAME,
                c.DATA_TYPE,
                c.IS_NULLABLE,
                c.COLUMN_DEFAULT,
                c.COLUMN_KEY,
                c.EXTRA,
                k.REFERENCED_TABLE_NAME,
                k.REFERENCED_COLUMN_NAME
            FROM
                information_schema.COLUMNS c
            LEFT JOIN
                information_schema.KEY_COLUMN_USAGE k ON c.TABLE_NAME = k.TABLE_NAME AND c.COLUMN_NAME = k.COLUMN_NAME AND c.TABLE_SCHEMA = k.TABLE_SCHEMA AND k.REFERENCED_TABLE_NAME IS NOT NULL
            WHERE
                c.TABLE_NAME = ? AND c.TABLE_SCHEMA = DATABASE()
            ORDER BY
                c.ORDINAL_POSITION";

            let rows = sqlx::query(query)
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(|e| e.to_string())?;

            let schema: Vec<ColumnSchema> = rows
                .iter()
                .map(|row| {
                    let is_nullable_str: String = row.try_get(2).unwrap_or_default();
                    let col_key: String = row.try_get(4).unwrap_or_default();
                    let user_default: Option<String> = row.try_get(3).ok();
                    let extra: String = row.try_get(5).unwrap_or_default();
                    let ref_table: Option<String> = row.try_get(6).ok();
                    let ref_col: Option<String> = row.try_get(7).ok();

                    let foreign_key = if let (Some(t), Some(c)) = (ref_table, ref_col) {
                        if !t.is_empty() && !c.is_empty() {
                            Some(crate::models::ForeignKey {
                                referenced_table: t,
                                referenced_column: c,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    ColumnSchema {
                        name: row.try_get(0).unwrap_or_default(),
                        type_name: row.try_get(1).unwrap_or_default(),
                        is_nullable: is_nullable_str == "YES",
                        is_primary_key: col_key == "PRI" || col_key == "PRIMARY KEY",
                        is_auto_increment: extra.contains("auto_increment")
                            || extra.contains("nextval"),
                        is_unique: col_key == "UNI" || col_key == "UNIQUE",
                        default_value: user_default,
                        foreign_key,
                    }
                })
                .collect();
            Ok(schema)
        }
        PoolWrapper::Sqlite(p) => {
            let query = format!(
                "PRAGMA table_info({})",
                escape_identifier(&table_name, "sqlite")
            );
            let rows = sqlx::query(&query)
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch schema: {}", e))?;

            let mut schema: Vec<ColumnSchema> = rows.iter().map(parse_sqlite_schema_row).collect();

            // SQLite FK
            let fk_query = format!(
                "PRAGMA foreign_key_list({})",
                escape_identifier(&table_name, "sqlite")
            );
            if let Ok(fk_rows) = sqlx::query(&fk_query).fetch_all(&p).await {
                for fk_row in fk_rows {
                    let from_col: String = fk_row.try_get(3).unwrap_or_default();
                    let to_table: String = fk_row.try_get(2).unwrap_or_default();
                    let to_col: String = fk_row.try_get(4).unwrap_or_default();

                    if let Some(col) = schema.iter_mut().find(|c| c.name == from_col) {
                        col.foreign_key = Some(crate::models::ForeignKey {
                            referenced_table: to_table,
                            referenced_column: to_col,
                        });
                    }
                }
            }
            Ok(schema)
        }
    }
}

#[tauri::command]
pub async fn truncate_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!("TRUNCATE TABLE {}", escape_identifier(&table_name, "mysql"));
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to truncate table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            let query = format!(
                "TRUNCATE TABLE {}",
                escape_identifier(&table_name, "postgres")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to truncate table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(p) => {
            let query = format!("DELETE FROM {}", escape_identifier(&table_name, "sqlite"));
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to truncate table: {}", e))?;
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn drop_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!("DROP TABLE {}", escape_identifier(&table_name, "mysql"));
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to drop table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            let query = format!("DROP TABLE {}", escape_identifier(&table_name, "postgres"));
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to drop table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(p) => {
            let query = format!("DROP TABLE {}", escape_identifier(&table_name, "sqlite"));
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to drop table: {}", e))?;
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn duplicate_table(
    state: State<'_, AppState>,
    connection_string: String,
    source_table: String,
    new_table: String,
    include_data: bool,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let escaped_new = escape_identifier(&new_table, "mysql");
            let escaped_source = escape_identifier(&source_table, "mysql");
            let query = format!(
                "CREATE TABLE {} AS SELECT * FROM {}{}",
                escaped_new,
                escaped_source,
                if include_data { "" } else { " WHERE 1=0" }
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to duplicate table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            let escaped_new = escape_identifier(&new_table, "postgres");
            let escaped_source = escape_identifier(&source_table, "postgres");
            let query = format!(
                "CREATE TABLE {} AS SELECT * FROM {}{}",
                escaped_new,
                escaped_source,
                if include_data { "" } else { " WITH NO DATA" } // Postgres uses WITH NO DATA
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to duplicate table: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(p) => {
            let escaped_new = escape_identifier(&new_table, "sqlite");
            let escaped_source = escape_identifier(&source_table, "sqlite");
            let query = format!(
                "CREATE TABLE {} AS SELECT * FROM {}{}",
                escaped_new,
                escaped_source,
                if include_data { "" } else { " WHERE 1=0" }
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to duplicate table: {}", e))?;
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn get_databases(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let rows = sqlx::query("SHOW DATABASES")
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch databases: {}", e))?;
            let dbs: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(dbs)
        }
        PoolWrapper::Postgres(p) => {
            // Added ::TEXT cast to fix PostgreSQL type issue
            let rows = sqlx::query("SELECT datname::TEXT FROM pg_database WHERE datistemplate = false AND datallowconn = true")
                 .fetch_all(&p).await.map_err(|e| format!("Failed to fetch databases: {}", e))?;
            let dbs: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(dbs)
        }
        PoolWrapper::Sqlite(p) => {
            let rows = sqlx::query("SELECT file FROM pragma_database_list WHERE name='main'")
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch databases: {}", e))?;
            let dbs: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(dbs)
        }
    }
}

fn validate_type_name(type_name: &str) -> Result<(), String> {
    let value = type_name.trim();
    if value.is_empty()
        || value.len() > 128
        || !value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '_' | ' ' | '(' | ')' | ',' | '.' | '[' | ']')
        })
    {
        return Err(format!("Unsupported or unsafe SQL type: {type_name}"));
    }
    Ok(())
}

fn normalize_referential_action(action: &str) -> Result<&'static str, String> {
    match action.trim().to_ascii_uppercase().as_str() {
        "NO ACTION" => Ok("NO ACTION"),
        "RESTRICT" => Ok("RESTRICT"),
        "CASCADE" => Ok("CASCADE"),
        "SET NULL" => Ok("SET NULL"),
        "SET DEFAULT" => Ok("SET DEFAULT"),
        _ => Err("Unsupported foreign-key action".to_string()),
    }
}

fn generate_create_table_sql(
    table_name: &str,
    columns: &[ColumnSchema],
    foreign_keys: &[ForeignKeyInput],
    db_type: &str,
) -> Result<String, String> {
    if table_name.trim().is_empty() || columns.is_empty() || columns.len() > 256 {
        return Err("A table must have a name and between 1 and 256 columns".to_string());
    }
    if foreign_keys.len() > 256 {
        return Err("A table cannot contain more than 256 foreign keys".to_string());
    }

    let cols_sql: Vec<String> = columns
        .iter()
        .map(|col| -> Result<String, String> {
            validate_type_name(&col.type_name)?;
            if col.name.trim().is_empty() {
                return Err("Column names cannot be empty".to_string());
            }
            // Handle PostgreSQL SERIAL types
            let is_postgres_auto = db_type == "postgres"
                && (col.is_auto_increment
                    || col.default_value.as_deref() == Some("AUTO_INCREMENT"));

            // Correctly handling type names for Postgres SERIAL/BIGSERIAL
            let type_str = if is_postgres_auto {
                match col.type_name.to_lowercase().as_str() {
                    "integer" | "int" | "int4" => "SERIAL".to_string(),
                    "bigint" | "int8" => "BIGSERIAL".to_string(),
                    "smallint" | "int2" => "SMALLSERIAL".to_string(),
                    "serial" => "SERIAL".to_string(),
                    "bigserial" => "BIGSERIAL".to_string(),
                    _ => col.type_name.clone(),
                }
            } else {
                col.type_name.clone()
            };

            let col_name = escape_identifier(&col.name, db_type);
            let mut line = format!("{} {}", col_name, type_str);

            // For SERIAL types, don't add NOT NULL (it's implicit) or DEFAULT
            if !col.is_nullable && !is_postgres_auto {
                line.push_str(" NOT NULL");
            }

            if !is_postgres_auto {
                if let Some(def) = &col.default_value {
                    if !def.is_empty()
                        && def != "AUTO_INCREMENT"
                        && !def.starts_with("nextval")
                        && !def.contains("::")
                    {
                        // Handle special defaults
                        let def_val = if def == "CURRENT_TIMESTAMP"
                            || def == "NULL"
                            || def == "TRUE"
                            || def == "FALSE"
                            || def.chars().all(|c| c.is_numeric() || c == '.')
                        {
                            def.clone()
                        } else {
                            format!("'{}'", def.replace('\'', "''"))
                        };
                        line.push_str(&format!(" DEFAULT {}", def_val));
                    }
                }
            }

            if col.is_primary_key {
                line.push_str(" PRIMARY KEY");
            }

            if col.is_auto_increment && db_type == "mysql" {
                line.push_str(" AUTO_INCREMENT");
            }

            if col.is_unique && !col.is_primary_key {
                line.push_str(" UNIQUE");
            }

            Ok(line)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut defs = cols_sql;

    // Add Foreign Keys
    for fk in foreign_keys {
        if fk.column.trim().is_empty()
            || fk.ref_table.trim().is_empty()
            || fk.ref_column.trim().is_empty()
        {
            return Err("Foreign-key identifiers cannot be empty".to_string());
        }
        let on_delete = normalize_referential_action(&fk.on_delete)?;
        let on_update = normalize_referential_action(&fk.on_update)?;
        let fk_clause = format!(
            "FOREIGN KEY ({}) REFERENCES {}({}) ON DELETE {} ON UPDATE {}",
            escape_identifier(&fk.column, db_type),
            escape_identifier(&fk.ref_table, db_type),
            escape_identifier(&fk.ref_column, db_type),
            on_delete,
            on_update
        );
        defs.push(fk_clause);
    }

    let q_table_name = escape_identifier(table_name, db_type);
    Ok(format!(
        "CREATE TABLE IF NOT EXISTS {} (\n    {}\n);",
        q_table_name,
        defs.join(",\n    ")
    ))
}

#[tauri::command]
pub async fn create_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!(
                "CREATE DATABASE {}",
                escape_identifier(&database_name, "mysql")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create database: {}", e))?;
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            let query = format!(
                "CREATE DATABASE {}",
                escape_identifier(&database_name, "postgres")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create database: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(_) => {
            Err("SQLite does not support creating databases via SQL".to_string())
        }
    }
}

#[tauri::command]
pub async fn duplicate_database(
    state: State<'_, AppState>,
    connection_string: String,
    source_database: String,
    target_database: String,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            // MySQL: Create new DB, then copy tables
            let escaped_target = escape_identifier(&target_database, "mysql");
            let escaped_source = escape_identifier(&source_database, "mysql");
            sqlx::query(&format!("CREATE DATABASE {}", escaped_target))
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create target database: {}", e))?;

            let rows = sqlx::query(&format!("SHOW TABLES FROM {}", escaped_source))
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Failed to fetch tables: {}", e))?;

            for row in rows {
                let table: String = row.try_get(0).unwrap_or_default();
                // Copy table structure and data
                let escaped_table = escape_identifier(&table, "mysql");
                let query = format!(
                    "CREATE TABLE {}.{} AS SELECT * FROM {}.{}",
                    escaped_target, escaped_table, escaped_source, escaped_table
                );
                sqlx::query(&query)
                    .execute(&p)
                    .await
                    .map_err(|e| format!("Failed to copy table {}: {}", table, e))?;
            }
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            // Postgres: Use TEMPLATE to duplicate database
            // First, we might need to disconnect other sessions, but for a simple UI this is usually okay if not in use.
            let query = format!(
                "CREATE DATABASE {} WITH TEMPLATE {}",
                escape_identifier(&target_database, "postgres"),
                escape_identifier(&source_database, "postgres")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to duplicate database: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(_) => {
            // Copy file?
            Err("Duplicate database not supported for SQLite in this mode".to_string())
        }
    }
}

#[tauri::command]
pub async fn create_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    columns: Vec<ColumnSchema>,
    foreign_keys: Vec<ForeignKeyInput>,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let db_type = match pool {
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
        PoolWrapper::Sqlite(_) => "sqlite",
    };

    let sql = generate_create_table_sql(&table_name, &columns, &foreign_keys, db_type)?;

    match pool {
        PoolWrapper::Mysql(p) => {
            sqlx::query(&sql)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create table: {}", e))?;
        }
        PoolWrapper::Postgres(p) => {
            // Execute. Note: SERIAL implies sequence creation automatically.
            sqlx::query(&sql)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create table: {}", e))?;
        }
        PoolWrapper::Sqlite(p) => {
            sqlx::query(&sql)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to create table: {}", e))?;
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn delete_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!(
                "DROP DATABASE {}",
                escape_identifier(&database_name, "mysql")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to delete database: {}", e))?;
            Ok(())
        }
        PoolWrapper::Postgres(p) => {
            let query = format!(
                "DROP DATABASE {}",
                escape_identifier(&database_name, "postgres")
            );
            sqlx::query(&query)
                .execute(&p)
                .await
                .map_err(|e| format!("Failed to delete database: {}", e))?;
            Ok(())
        }
        PoolWrapper::Sqlite(_) => {
            Err("SQLite does not support deleting databases via SQL".to_string())
        }
    }
}

/// Build a parameterized filter. Identifiers are quoted and values are always
/// bound separately, so renderer input can never alter query structure.
fn build_where_clause(
    filters: &[FilterCondition],
    db_type: &str,
) -> Result<(String, Vec<String>), String> {
    if filters.len() > 50 {
        return Err("Too many filter conditions (maximum 50)".into());
    }

    let mut conditions = Vec::new();
    let mut values = Vec::new();
    for filter in filters.iter().filter(|filter| filter.enabled) {
        if filter.column.trim().is_empty() {
            return Err("Filter column cannot be empty".into());
        }
        let column = escape_identifier(filter.column.trim(), db_type);
        let comparison = match filter.operator.as_str() {
            "is_null" => {
                conditions.push(format!("{} IS NULL", column));
                continue;
            }
            "is_not_null" => {
                conditions.push(format!("{} IS NOT NULL", column));
                continue;
            }
            "equals" => "=",
            "not_equals" => "!=",
            "contains" => "LIKE",
            "not_contains" => "NOT LIKE",
            "starts_with" => "LIKE",
            "ends_with" => "LIKE",
            "greater_than" => ">",
            "less_than" => "<",
            "greater_than_or_equal" => ">=",
            "less_than_or_equal" => "<=",
            _ => return Err("Unsupported filter operator".into()),
        };

        let value = match filter.operator.as_str() {
            "contains" | "not_contains" => format!("%{}%", filter.value),
            "starts_with" => format!("{}%", filter.value),
            "ends_with" => format!("%{}", filter.value),
            _ => filter.value.clone(),
        };
        values.push(value);
        let placeholder = if db_type == "postgres" {
            format!("${}", values.len())
        } else {
            "?".to_string()
        };
        conditions.push(format!("{} {} {}", column, comparison, placeholder));
    }

    Ok(if conditions.is_empty() {
        (String::new(), values)
    } else {
        (format!("WHERE {}", conditions.join(" AND ")), values)
    })
}

fn build_order_by(sort: &Option<SortState>, db_type: &str) -> Result<String, String> {
    let Some(sort) = sort else {
        return Ok(String::new());
    };
    if sort.column.trim().is_empty() {
        return Ok(String::new());
    }
    let direction = match sort.direction.to_ascii_uppercase().as_str() {
        "ASC" => "ASC",
        "DESC" => "DESC",
        _ => return Err("Sort direction must be ASC or DESC".into()),
    };
    Ok(format!(
        "ORDER BY {} {}",
        escape_identifier(sort.column.trim(), db_type),
        direction
    ))
}

#[cfg(test)]
mod security_tests {
    use super::{
        build_order_by, build_where_clause, normalize_referential_action, safe_export_filename,
        validate_type_name, FilterCondition, SortState,
    };

    #[test]
    fn filter_payloads_are_kept_out_of_query_structure() {
        let filters = vec![FilterCondition {
            id: "1".into(),
            enabled: true,
            column: "name\" OR 1=1 --".into(),
            operator: "equals".into(),
            value: "'; DROP TABLE users; --".into(),
        }];

        let (clause, values) = build_where_clause(&filters, "postgres").unwrap();

        assert_eq!(clause, "WHERE \"name\"\" OR 1=1 --\" = $1");
        assert!(!clause.contains("DROP TABLE"));
        assert_eq!(values, vec!["'; DROP TABLE users; --"]);
    }

    #[test]
    fn unsupported_filter_and_sort_tokens_are_rejected() {
        let filters = vec![FilterCondition {
            id: "1".into(),
            enabled: true,
            column: "id".into(),
            operator: "equals OR 1=1".into(),
            value: "1".into(),
        }];
        assert!(build_where_clause(&filters, "sqlite").is_err());

        let sort = Some(SortState {
            column: "id".into(),
            direction: "DESC; DROP TABLE users".into(),
        });
        assert!(build_order_by(&sort, "sqlite").is_err());
    }

    #[test]
    fn ddl_tokens_and_export_paths_are_constrained() {
        assert!(validate_type_name("VARCHAR(255)").is_ok());
        assert!(validate_type_name("TEXT; DROP TABLE users").is_err());
        assert_eq!(normalize_referential_action("cascade").unwrap(), "CASCADE");
        assert!(normalize_referential_action("CASCADE; DROP TABLE users").is_err());
        assert_eq!(
            safe_export_filename("../../users/passwords", 7),
            "0007_______users_passwords.sql"
        );
    }
}

#[tauri::command]
pub async fn get_table_data(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    page: i32,
    page_size: i32,
    filters: Vec<FilterCondition>,
    sort: Option<SortState>,
) -> Result<TableDataResponse, String> {
    if page < 1 || !(1..=1000).contains(&page_size) {
        return Err("Page must be positive and page size must be between 1 and 1000".into());
    }
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let offset = (page as i64 - 1) * page_size as i64;

    match pool {
        PoolWrapper::Mysql(p) => {
            let escaped_table = escape_identifier(&table_name, "mysql");
            let (where_clause, values) = build_where_clause(&filters, "mysql")?;
            let order_by = build_order_by(&sort, "mysql")?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(&data_query);
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::mysql::MySqlRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Data fetch failed: {}", e))?;

            let mut result_data = process_rows_with_decimal!(data_rows);

            // If no rows, fetch column names from schema
            if result_data.columns.is_empty() {
                let cols_query = format!("DESCRIBE {}", escaped_table);
                let col_rows: Vec<sqlx::mysql::MySqlRow> = sqlx::query(&cols_query)
                    .fetch_all(&p)
                    .await
                    .unwrap_or_default();
                result_data.columns = col_rows
                    .iter()
                    .filter_map(|r| r.try_get::<String, _>(0).ok())
                    .collect();
            }

            let mut count_statement = sqlx::query_as::<_, (i64,)>(&count_query);
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| format!("Count fetch failed: {}", e))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
        PoolWrapper::Postgres(p) => {
            let escaped_table = escape_identifier(&table_name, "postgres");
            let (where_clause, values) = build_where_clause(&filters, "postgres")?;
            let order_by = build_order_by(&sort, "postgres")?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(&data_query);
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::postgres::PgRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Data fetch failed: {}", e))?;

            let mut result_data = process_rows_with_decimal!(data_rows);

            // If no rows, fetch column names from information_schema
            if result_data.columns.is_empty() {
                let col_rows: Vec<sqlx::postgres::PgRow> = sqlx::query(
                    "SELECT column_name::TEXT FROM information_schema.columns
                     WHERE table_name = $1 ORDER BY ordinal_position",
                )
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .unwrap_or_default();
                result_data.columns = col_rows
                    .iter()
                    .filter_map(|r| r.try_get::<String, _>(0).ok())
                    .collect();
            }

            let mut count_statement = sqlx::query_as::<_, (i64,)>(&count_query);
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| format!("Count fetch failed: {}", e))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
        PoolWrapper::Sqlite(p) => {
            let escaped_table = escape_identifier(&table_name, "sqlite");
            let (where_clause, values) = build_where_clause(&filters, "sqlite")?;
            let order_by = build_order_by(&sort, "sqlite")?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(&data_query);
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::sqlite::SqliteRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| format!("Data fetch failed: {}", e))?;

            let mut result_data = process_rows_sqlite!(data_rows);

            // If no rows, fetch column names from PRAGMA table_info
            if result_data.columns.is_empty() {
                let cols_query = format!("PRAGMA table_info({})", escaped_table);
                let col_rows: Vec<sqlx::sqlite::SqliteRow> = sqlx::query(&cols_query)
                    .fetch_all(&p)
                    .await
                    .unwrap_or_default();
                // PRAGMA table_info returns: cid, name, type, notnull, dflt_value, pk
                // Column name is at index 1
                result_data.columns = col_rows
                    .iter()
                    .filter_map(|r| r.try_get::<String, _>(1).ok())
                    .collect();
            }

            let mut count_statement = sqlx::query_as::<_, (i64,)>(&count_query);
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| format!("Count fetch failed: {}", e))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
    }
}
