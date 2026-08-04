use crate::commands::filter::FilterGroup;
#[cfg(test)]
use crate::commands::filter::{FilterCondition, FilterNode};
use crate::db::{AppState, PoolWrapper};
use crate::models::{ColumnSchema, QueryResult};
use crate::services::filter_sql::{build_order_by, build_where_clause, SortState};
#[cfg(test)]
use crate::services::query_policy::is_read_only_statement;
use crate::services::query_policy::{
    account_query_result, is_read_only_query, query_safety_confirmation, MAX_QUERY_BYTES,
    MAX_QUERY_STATEMENTS, QUERY_BUDGET_OVERRIDE_CONFIRMATION, RELAXED_QUERY_RESULT_BYTES,
    RELAXED_QUERY_RESULT_ROWS, RELAXED_QUERY_TIMEOUT_SECONDS,
};
use crate::services::schema_sql::{generate_create_table_sql, ForeignKeyInput};
#[cfg(test)]
use crate::services::schema_sql::{normalize_referential_action, validate_type_name};
use crate::utils::{escape_identifier, split_sql_statements};
use futures_util::{StreamExt, TryStreamExt};
use serde::Serialize;
use sqlx::{Column, Row, TypeInfo};
use tauri::{self, State};

#[derive(Serialize, Clone, Debug)]
pub struct TableDataResponse {
    pub data: QueryResult,
    pub total_count: i64,
}

const MAX_SCHEMA_IMPORT_FILES: usize = 1_000;
const MAX_SCHEMA_FILE_BYTES: u64 = 10 * 1024 * 1024;

fn mssql_cell_to_string(value: &tiberius::ColumnData<'_>) -> String {
    use tiberius::ColumnData;

    match value {
        ColumnData::U8(value) => value.map(|value| value.to_string()),
        ColumnData::I16(value) => value.map(|value| value.to_string()),
        ColumnData::I32(value) => value.map(|value| value.to_string()),
        ColumnData::I64(value) => value.map(|value| value.to_string()),
        ColumnData::F32(value) => value.map(|value| value.to_string()),
        ColumnData::F64(value) => value.map(|value| value.to_string()),
        ColumnData::Bit(value) => value.map(|value| value.to_string()),
        ColumnData::String(value) => value.as_ref().map(|value| value.to_string()),
        ColumnData::Guid(value) => value.map(|value| value.to_string()),
        ColumnData::Binary(value) => value.as_ref().map(|bytes| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        }),
        ColumnData::Numeric(value) => value.map(|value| value.to_string()),
        ColumnData::Xml(value) => value.as_ref().map(|value| format!("{value:?}")),
        ColumnData::DateTime(value) => value.map(|value| format!("{value:?}")),
        ColumnData::SmallDateTime(value) => value.map(|value| format!("{value:?}")),
        ColumnData::Time(value) => value.map(|value| format!("{value:?}")),
        ColumnData::Date(value) => value.map(|value| format!("{value:?}")),
        ColumnData::DateTime2(value) => value.map(|value| format!("{value:?}")),
        ColumnData::DateTimeOffset(value) => value.map(|value| format!("{value:?}")),
    }
    .unwrap_or_else(|| "NULL".to_string())
}

fn mssql_rows_to_result(rows: Vec<tiberius::Row>) -> QueryResult {
    let columns = rows
        .first()
        .map(|row| {
            row.columns()
                .iter()
                .map(|column| column.name().to_string())
                .collect()
        })
        .unwrap_or_default();
    let rows = rows
        .iter()
        .map(|row| {
            row.cells()
                .map(|(_, value)| mssql_cell_to_string(value))
                .collect()
        })
        .collect();
    QueryResult { columns, rows }
}

fn oracle_select_result(
    connection: &oracle::Connection,
    statement: &str,
) -> Result<QueryResult, String> {
    let result_set = connection
        .query(statement, &[])
        .map_err(|_| "Oracle query failed".to_string())?;
    let columns = result_set
        .column_info()
        .iter()
        .map(|column| column.name().to_string())
        .collect();
    let mut result_rows = Vec::new();
    for row in result_set {
        let row = row.map_err(|_| "Failed to read an Oracle query row".to_string())?;
        result_rows.push(row.sql_values().iter().map(ToString::to_string).collect());
    }
    Ok(QueryResult {
        columns,
        rows: result_rows,
    })
}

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

    let db_type = pool.engine_name();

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

    let pool = crate::db::get_write_connection(&state, &connection_string)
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
                            PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
                                log.push_str(&format!(
                                    "Skipped {}: schema import is not available for this engine yet\n",
                                    filename
                                ));
                                file_error = true;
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
    budget_override_confirmation: Option<String>,
    safety_confirmation: Option<String>,
) -> Result<Vec<QueryResult>, String> {
    if query.trim().is_empty() {
        return Err("Query cannot be empty".to_string());
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err("Query exceeds the 5 MiB safety limit".to_string());
    }
    let policy = crate::db::get_session_policy(&state, &connection_string)?;
    let relaxed = match budget_override_confirmation.as_deref() {
        None => false,
        Some(QUERY_BUDGET_OVERRIDE_CONFIRMATION) => true,
        Some(_) => return Err("The one-time query budget confirmation did not match".to_string()),
    };
    let query_timeout_seconds = if relaxed {
        RELAXED_QUERY_TIMEOUT_SECONDS
    } else {
        policy.query_timeout_seconds
    };
    let row_limit = if relaxed {
        RELAXED_QUERY_RESULT_ROWS
    } else {
        policy.query_row_limit
    };
    let result_byte_limit = if relaxed {
        RELAXED_QUERY_RESULT_BYTES
    } else {
        policy.query_result_limit_bytes
    };
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let mysql = matches!(pool, PoolWrapper::Mysql(_));
    if policy.read_only && !is_read_only_query(&query, mysql) {
        return Err(
            "This connection is read-only; only explicitly read-only SQL statements are allowed"
                .to_string(),
        );
    }
    if let Some(required) = query_safety_confirmation(&query, mysql, &policy.environment) {
        if safety_confirmation.as_deref() != Some(required.phrase) {
            return Err(format!(
                "QUERY_SAFETY_CONFIRMATION_REQUIRED|{}|{}",
                required.phrase, required.reason
            ));
        }
    }

    match pool {
        PoolWrapper::Mysql(p) => {
            let stmts = split_sql_statements(&query, true);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let mut results = Vec::new();
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(query_timeout_seconds),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(row_limit.saturating_sub(total_rows) + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| format!("Query timed out after {query_timeout_seconds} seconds"))?
                .map_err(|e| format!("Query failed: {}", e))?;
                let res = process_rows_with_decimal!(rows);
                account_query_result(
                    &res,
                    &mut total_rows,
                    &mut total_bytes,
                    row_limit,
                    result_byte_limit,
                )?;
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
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(query_timeout_seconds),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(row_limit.saturating_sub(total_rows) + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| format!("Query timed out after {query_timeout_seconds} seconds"))?
                .map_err(|e| format!("Query failed: {}", e))?;
                let res = process_rows_with_decimal!(rows);
                account_query_result(
                    &res,
                    &mut total_rows,
                    &mut total_bytes,
                    row_limit,
                    result_byte_limit,
                )?;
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
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(query_timeout_seconds),
                    sqlx::query(&stmt)
                        .fetch(&p)
                        .take(row_limit.saturating_sub(total_rows) + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| format!("Query timed out after {query_timeout_seconds} seconds"))?
                .map_err(|e| format!("Query failed: {}", e))?;
                let res = process_rows_sqlite!(rows);
                account_query_result(
                    &res,
                    &mut total_rows,
                    &mut total_bytes,
                    row_limit,
                    result_byte_limit,
                )?;
                results.push(res);
            }
            Ok(results)
        }
        PoolWrapper::Mssql(client) => {
            let statements = split_sql_statements(&query, false);
            if statements.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let mut client = client.lock().await;
            let mut results = Vec::new();
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;
            for statement in statements {
                let result_sets = tokio::time::timeout(
                    std::time::Duration::from_secs(query_timeout_seconds),
                    async {
                        client
                            .simple_query(statement)
                            .await
                            .map_err(|_| "SQL Server query failed".to_string())?
                            .into_results()
                            .await
                            .map_err(|_| "Failed to read SQL Server query results".to_string())
                    },
                )
                .await
                .map_err(|_| format!("Query timed out after {query_timeout_seconds} seconds"))??;
                if result_sets.is_empty() {
                    results.push(QueryResult {
                        columns: vec![],
                        rows: vec![],
                    });
                } else {
                    for rows in result_sets {
                        let result = mssql_rows_to_result(rows);
                        account_query_result(
                            &result,
                            &mut total_rows,
                            &mut total_bytes,
                            row_limit,
                            result_byte_limit,
                        )?;
                        results.push(result);
                    }
                }
            }
            Ok(results)
        }
        PoolWrapper::Oracle(connection) => {
            let statements = split_sql_statements(&query, false);
            if statements.len() > MAX_QUERY_STATEMENTS {
                return Err("A query batch cannot exceed 100 statements".to_string());
            }
            let read_only_statements: Vec<bool> = statements
                .iter()
                .map(|statement| is_read_only_query(statement, false))
                .collect();
            let connection = connection.clone();
            let task = tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let mut results = Vec::new();
                for (statement, read_only) in statements.iter().zip(read_only_statements) {
                    if read_only {
                        results.push(oracle_select_result(&connection, statement)?);
                    } else {
                        connection
                            .execute(statement, &[])
                            .map_err(|_| "Oracle statement failed".to_string())?;
                        results.push(QueryResult {
                            columns: vec![],
                            rows: vec![],
                        });
                    }
                }
                Ok::<_, String>(results)
            });
            let results =
                tokio::time::timeout(std::time::Duration::from_secs(query_timeout_seconds), task)
                    .await
                    .map_err(|_| format!("Query timed out after {query_timeout_seconds} seconds"))?
                    .map_err(|_| "Oracle query worker failed".to_string())??;
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;
            for result in &results {
                account_query_result(
                    result,
                    &mut total_rows,
                    &mut total_bytes,
                    row_limit,
                    result_byte_limit,
                )?;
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
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .query(
                    "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = @P1 ORDER BY ORDINAL_POSITION",
                    &[&table_name],
                )
                .await
                .map_err(|_| "Failed to fetch SQL Server columns".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read SQL Server columns".to_string())?;
            Ok(rows
                .iter()
                .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                .collect())
        }
        PoolWrapper::Oracle(connection) => {
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let rows = connection
                    .query_as::<String>(
                        "SELECT COLUMN_NAME FROM USER_TAB_COLUMNS WHERE TABLE_NAME = :1 ORDER BY COLUMN_ID",
                        &[&table_name.to_uppercase()],
                    )
                    .map_err(|_| "Failed to fetch Oracle columns".to_string())?;
                rows.map(|row| {
                    row.map_err(|_| "Failed to read an Oracle column name".to_string())
                })
                .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| "Oracle column discovery worker failed".to_string())?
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
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .simple_query("SELECT TABLE_NAME FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME")
                .await
                .map_err(|_| "Failed to fetch SQL Server tables".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read SQL Server tables".to_string())?;
            Ok(rows
                .iter()
                .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                .collect())
        }
        PoolWrapper::Oracle(connection) => {
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let rows = connection
                    .query_as::<String>(
                        "SELECT TABLE_NAME FROM USER_TABLES ORDER BY TABLE_NAME",
                        &[],
                    )
                    .map_err(|_| "Failed to fetch Oracle tables".to_string())?;
                rows.map(|row| row.map_err(|_| "Failed to read an Oracle table name".to_string()))
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| "Oracle table discovery worker failed".to_string())?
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
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .query(
                    "SELECT c.COLUMN_NAME, c.DATA_TYPE, c.IS_NULLABLE, CAST(c.COLUMN_DEFAULT AS NVARCHAR(MAX)), CASE WHEN pk.COLUMN_NAME IS NULL THEN 0 ELSE 1 END, COLUMNPROPERTY(OBJECT_ID(c.TABLE_SCHEMA + '.' + c.TABLE_NAME), c.COLUMN_NAME, 'IsIdentity') FROM INFORMATION_SCHEMA.COLUMNS c LEFT JOIN (SELECT ku.TABLE_SCHEMA, ku.TABLE_NAME, ku.COLUMN_NAME FROM INFORMATION_SCHEMA.TABLE_CONSTRAINTS tc JOIN INFORMATION_SCHEMA.KEY_COLUMN_USAGE ku ON tc.CONSTRAINT_NAME = ku.CONSTRAINT_NAME AND tc.TABLE_SCHEMA = ku.TABLE_SCHEMA WHERE tc.CONSTRAINT_TYPE = 'PRIMARY KEY') pk ON pk.TABLE_SCHEMA = c.TABLE_SCHEMA AND pk.TABLE_NAME = c.TABLE_NAME AND pk.COLUMN_NAME = c.COLUMN_NAME WHERE c.TABLE_NAME = @P1 ORDER BY c.ORDINAL_POSITION",
                    &[&table_name],
                )
                .await
                .map_err(|_| "Failed to fetch SQL Server table schema".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read SQL Server table schema".to_string())?;
            Ok(rows
                .iter()
                .map(|row| ColumnSchema {
                    name: row.get::<&str, _>(0).unwrap_or_default().to_string(),
                    type_name: row.get::<&str, _>(1).unwrap_or_default().to_string(),
                    is_nullable: row.get::<&str, _>(2) == Some("YES"),
                    default_value: row.get::<&str, _>(3).map(str::to_string),
                    is_primary_key: row.get::<i32, _>(4).unwrap_or_default() == 1,
                    is_auto_increment: row.get::<i32, _>(5).unwrap_or_default() == 1,
                    is_unique: false,
                    foreign_key: None,
                })
                .collect())
        }
        PoolWrapper::Oracle(connection) => {
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let rows = connection
                    .query(
                        "SELECT c.COLUMN_NAME, c.DATA_TYPE, c.NULLABLE, c.DATA_DEFAULT, c.IDENTITY_COLUMN, CASE WHEN pk.COLUMN_NAME IS NULL THEN 'NO' ELSE 'YES' END FROM USER_TAB_COLUMNS c LEFT JOIN (SELECT cols.TABLE_NAME, cols.COLUMN_NAME FROM USER_CONSTRAINTS cons JOIN USER_CONS_COLUMNS cols ON cons.CONSTRAINT_NAME = cols.CONSTRAINT_NAME WHERE cons.CONSTRAINT_TYPE = 'P') pk ON pk.TABLE_NAME = c.TABLE_NAME AND pk.COLUMN_NAME = c.COLUMN_NAME WHERE c.TABLE_NAME = :1 ORDER BY c.COLUMN_ID",
                        &[&table_name.to_uppercase()],
                    )
                    .map_err(|_| "Failed to fetch Oracle table schema".to_string())?;
                let mut schema = Vec::new();
                for row in rows {
                    let row = row.map_err(|_| "Failed to read an Oracle schema row".to_string())?;
                    schema.push(ColumnSchema {
                        name: row.get::<_, String>(0).unwrap_or_default(),
                        type_name: row.get::<_, String>(1).unwrap_or_default(),
                        is_nullable: row.get::<_, String>(2).unwrap_or_default() == "Y",
                        default_value: row.get::<_, Option<String>>(3).unwrap_or_default(),
                        is_auto_increment: row.get::<_, Option<String>>(4).unwrap_or_default().as_deref() == Some("YES"),
                        is_primary_key: row.get::<_, String>(5).unwrap_or_default() == "YES",
                        is_unique: false,
                        foreign_key: None,
                    });
                }
                Ok(schema)
            })
            .await
            .map_err(|_| "Oracle schema discovery worker failed".to_string())?
        }
    }
}

#[tauri::command]
pub async fn truncate_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Table truncation is not available for this database engine yet".to_string())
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
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Dropping tables is not available for this database engine yet".to_string())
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
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Duplicating tables is not available for this database engine yet".to_string())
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
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .simple_query("SELECT name FROM sys.databases WHERE database_id > 4 ORDER BY name")
                .await
                .map_err(|_| "Failed to fetch SQL Server databases".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read SQL Server databases".to_string())?;
            Ok(rows
                .iter()
                .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                .collect())
        }
        PoolWrapper::Oracle(_) => Ok(vec![]),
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

#[tauri::command]
pub async fn create_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Creating databases is not available for this database engine yet".to_string())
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
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Duplicating databases is not available for this database engine yet".to_string())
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
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let db_type = pool.engine_name();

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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            return Err("Creating tables is not available for this database engine yet".to_string())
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
    let pool = crate::db::get_write_connection(&state, &connection_string)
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
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            Err("Deleting databases is not available for this database engine yet".to_string())
        }
    }
}

#[cfg(test)]
mod security_tests {
    use super::{
        account_query_result, build_order_by, build_where_clause, is_read_only_statement,
        normalize_referential_action, safe_export_filename, validate_type_name, FilterCondition,
        FilterGroup, FilterNode, QueryResult, SortState,
    };

    #[test]
    fn filter_payloads_are_kept_out_of_query_structure() {
        let filters = FilterGroup {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: vec![FilterNode::Condition(FilterCondition {
                id: "1".into(),
                enabled: true,
                column: "name\" OR 1=1 --".into(),
                operator: "equals".into(),
                value: "'; DROP TABLE users; --".into(),
                value2: String::new(),
                path: String::new(),
            })],
        };

        let (clause, values) = build_where_clause(&filters, "postgres").unwrap();

        assert_eq!(clause, "WHERE (\"name\"\" OR 1=1 --\" = $1)");
        assert!(!clause.contains("DROP TABLE"));
        assert_eq!(values, vec!["'; DROP TABLE users; --"]);
    }

    #[test]
    fn unsupported_filter_and_sort_tokens_are_rejected() {
        let filters = FilterGroup {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: vec![FilterNode::Condition(FilterCondition {
                id: "1".into(),
                enabled: true,
                column: "id".into(),
                operator: "equals OR 1=1".into(),
                value: "1".into(),
                value2: String::new(),
                path: String::new(),
            })],
        };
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

    #[test]
    fn read_only_gate_blocks_writes_and_ignores_literals_and_comments() {
        assert!(is_read_only_statement(
            "/* harmless */ SELECT 'DROP TABLE users' AS example"
        ));
        assert!(is_read_only_statement(
            "WITH ids AS (SELECT id FROM users) SELECT * FROM ids"
        ));
        assert!(!is_read_only_statement(
            "WITH removed AS (DELETE FROM users RETURNING id) SELECT * FROM removed"
        ));
        assert!(!is_read_only_statement(
            "SET default_transaction_read_only = off"
        ));
        assert!(!is_read_only_statement("PRAGMA journal_mode = WAL"));
    }

    #[test]
    fn query_result_budgets_accumulate_across_result_sets() {
        let result = QueryResult {
            columns: vec!["value".into()],
            rows: vec![vec!["12345".into()], vec!["67890".into()]],
        };
        let mut rows = 0;
        let mut bytes = 0;
        account_query_result(&result, &mut rows, &mut bytes, 3, 100).unwrap();
        assert!(account_query_result(&result, &mut rows, &mut bytes, 3, 100).is_err());

        let mut rows = 0;
        let mut bytes = 0;
        assert!(account_query_result(&result, &mut rows, &mut bytes, 10, 5).is_err());
    }
}

#[tauri::command]
pub async fn get_table_data(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    page: i32,
    page_size: i32,
    filters: FilterGroup,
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
        PoolWrapper::Mssql(client) => {
            let (where_clause, values) = build_where_clause(&filters, "mssql")?;
            if !where_clause.is_empty() || !values.is_empty() {
                return Err(
                    "Grid filters are not available for SQL Server in this release; use the SQL editor for filtered queries"
                        .to_string(),
                );
            }
            let escaped_table = escape_identifier(&table_name, "mssql");
            let order_by = build_order_by(&sort, "mssql")?;
            let order_by = if order_by.is_empty() {
                "ORDER BY (SELECT NULL)".to_string()
            } else {
                order_by
            };
            let data_query = format!(
                "SELECT * FROM {escaped_table} {order_by} OFFSET {offset} ROWS FETCH NEXT {page_size} ROWS ONLY"
            );
            let count_query = format!("SELECT COUNT_BIG(*) AS row_count FROM {escaped_table}");
            let mut client = client.lock().await;
            let data_rows = client
                .simple_query(data_query)
                .await
                .map_err(|_| "Failed to fetch SQL Server table data".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read SQL Server table data".to_string())?;
            let mut data = mssql_rows_to_result(data_rows);
            if data.columns.is_empty() {
                let column_rows = client
                    .query(
                        "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = @P1 ORDER BY ORDINAL_POSITION",
                        &[&table_name],
                    )
                    .await
                    .map_err(|_| "Failed to fetch SQL Server columns".to_string())?
                    .into_first_result()
                    .await
                    .map_err(|_| "Failed to read SQL Server columns".to_string())?;
                data.columns = column_rows
                    .iter()
                    .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                    .collect();
            }
            let count_rows = client
                .simple_query(count_query)
                .await
                .map_err(|_| "Failed to count SQL Server table rows".to_string())?
                .into_first_result()
                .await
                .map_err(|_| "Failed to read the SQL Server row count".to_string())?;
            let total_count = count_rows
                .first()
                .and_then(|row| row.get::<i64, _>(0))
                .unwrap_or_default();
            Ok(TableDataResponse { data, total_count })
        }
        PoolWrapper::Oracle(connection) => {
            let (where_clause, values) = build_where_clause(&filters, "oracle")?;
            if !where_clause.is_empty() || !values.is_empty() {
                return Err(
                    "Grid filters are not available for Oracle in this release; use the SQL editor for filtered queries"
                        .to_string(),
                );
            }
            let escaped_table = escape_identifier(&table_name, "oracle");
            let order_by = build_order_by(&sort, "oracle")?;
            let data_query = format!(
                "SELECT * FROM {escaped_table} {order_by} OFFSET {offset} ROWS FETCH NEXT {page_size} ROWS ONLY"
            );
            let count_query = format!("SELECT COUNT(*) FROM {escaped_table}");
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| "Oracle connection lock failed".to_string())?;
                let mut data = oracle_select_result(&connection, &data_query)?;
                if data.columns.is_empty() {
                    let rows = connection
                        .query_as::<String>(
                            "SELECT COLUMN_NAME FROM USER_TAB_COLUMNS WHERE TABLE_NAME = :1 ORDER BY COLUMN_ID",
                            &[&table_name.to_uppercase()],
                        )
                        .map_err(|_| "Failed to fetch Oracle columns".to_string())?;
                    data.columns = rows.filter_map(Result::ok).collect();
                }
                let total_count = connection
                    .query_row_as::<i64>(&count_query, &[])
                    .map_err(|_| "Failed to count Oracle table rows".to_string())?;
                Ok(TableDataResponse { data, total_count })
            })
            .await
            .map_err(|_| "Oracle table data worker failed".to_string())?
        }
    }
}
