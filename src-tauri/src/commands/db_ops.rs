use crate::commands::filter::FilterGroup;
use crate::db::{AppState, PoolWrapper};
use crate::models::{ColumnSchema, QueryResult};
use crate::services::filter_sql::SortState;
use crate::services::schema_sql::{generate_create_table_sql, ForeignKeyInput};
use crate::utils::split_sql_statements;
use dbplus_core::ops;
pub use dbplus_core::ops::db_ops::*;
use tauri::{self, State};

#[tauri::command]
pub async fn execute_query(
    state: State<'_, AppState>,
    connection_string: String,
    query: String,
    budget_override_confirmation: Option<String>,
    safety_confirmation: Option<String>,
) -> Result<Vec<QueryResult>, String> {
    ops::db_ops::execute_query(
        &state,
        connection_string,
        query,
        budget_override_confirmation,
        safety_confirmation,
    )
    .await
}

#[tauri::command]
pub async fn get_columns(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_columns(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn get_tables(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_tables(&state, connection_string).await
}

#[tauri::command]
pub async fn get_table_schema(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<Vec<ColumnSchema>, String> {
    ops::db_ops::get_table_schema(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn truncate_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    ops::db_ops::truncate_table(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn drop_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
) -> Result<(), String> {
    ops::db_ops::drop_table(&state, connection_string, table_name).await
}

#[tauri::command]
pub async fn duplicate_table(
    state: State<'_, AppState>,
    connection_string: String,
    source_table: String,
    new_table: String,
    include_data: bool,
) -> Result<(), String> {
    ops::db_ops::duplicate_table(
        &state,
        connection_string,
        source_table,
        new_table,
        include_data,
    )
    .await
}

#[tauri::command]
pub async fn get_databases(
    state: State<'_, AppState>,
    connection_string: String,
) -> Result<Vec<String>, String> {
    ops::db_ops::get_databases(&state, connection_string).await
}

#[tauri::command]
pub async fn create_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    ops::db_ops::create_database(&state, connection_string, database_name).await
}

#[tauri::command]
pub async fn duplicate_database(
    state: State<'_, AppState>,
    connection_string: String,
    source_database: String,
    target_database: String,
) -> Result<(), String> {
    ops::db_ops::duplicate_database(&state, connection_string, source_database, target_database)
        .await
}

#[tauri::command]
pub async fn create_table(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    columns: Vec<ColumnSchema>,
    foreign_keys: Vec<ForeignKeyInput>,
) -> Result<(), String> {
    ops::db_ops::create_table(&state, connection_string, table_name, columns, foreign_keys).await
}

#[tauri::command]
pub async fn delete_database(
    state: State<'_, AppState>,
    connection_string: String,
    database_name: String,
) -> Result<(), String> {
    ops::db_ops::delete_database(&state, connection_string, database_name).await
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
    ops::db_ops::get_table_data(
        &state,
        connection_string,
        table_name,
        page,
        page_size,
        filters,
        sort,
    )
    .await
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

    let pool = crate::db::get_connection(&state, &connection_string).await?;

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

    let pool = crate::db::get_write_connection(&state, &connection_string).await?;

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
