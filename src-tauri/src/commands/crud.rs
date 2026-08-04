use crate::db::PoolWrapper;
use crate::utils::escape_identifier;
use crate::AppState;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{command, State};

#[derive(Debug, Serialize, Deserialize)]
pub struct RowIdentifier {
    pub columns: Vec<String>,
    pub values: Vec<Option<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CellUpdate {
    pub column: String,
    pub value: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BatchChange {
    pub operation: String, // "INSERT", "UPDATE", "DELETE"
    pub table_name: String,
    pub identifier: Option<RowIdentifier>, // For UPDATE/DELETE
    pub updates: Option<Vec<CellUpdate>>,  // For UPDATE
    pub insert_values: Option<std::collections::HashMap<String, Option<String>>>, // For INSERT
}

#[derive(Debug, Serialize)]
pub struct PreviewOperation {
    pub operation: String,
    pub parameterized_sql: String,
    pub parameter_count: usize,
}

#[derive(Debug, Serialize)]
pub struct ChangeImpactPreview {
    pub change_count: usize,
    pub insert_count: usize,
    pub update_count: usize,
    pub delete_count: usize,
    pub affected_row_estimate: u64,
    pub estimate_is_snapshot: bool,
    pub constraint_count: u64,
    pub trigger_count: u64,
    pub transaction_boundary: String,
    pub lock_risk: String,
    pub cancellation_behavior: String,
    pub operations: Vec<PreviewOperation>,
    pub limitations: Vec<String>,
}

struct OperationGuard<'a> {
    state: &'a AppState,
    id: Option<String>,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        if let Some(id) = &self.id {
            self.state.finish_operation(id);
        }
    }
}

fn operation_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("Operation cancelled; the active transaction was rolled back".to_string())
    } else {
        Ok(())
    }
}

fn validate_batch(changes: &[BatchChange]) -> Result<(), String> {
    if changes.is_empty() || changes.len() > 1_000 {
        return Err("A batch must contain between 1 and 1000 changes".to_string());
    }
    Ok(())
}

fn split_table_name(table_name: &str) -> (&str, &str) {
    table_name
        .split_once('.')
        .map(|(schema, table)| (schema.trim_matches('"'), table.trim_matches('"')))
        .unwrap_or(("public", table_name.trim_matches('"')))
}

async fn count_target_rows(
    pool: &PoolWrapper,
    delete_sql: &str,
    args: &[Option<String>],
) -> Option<u64> {
    let sql = delete_sql.replacen("DELETE FROM ", "SELECT COUNT(*) AS impact_count FROM ", 1);
    match pool {
        PoolWrapper::Sqlite(database) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg.clone());
            }
            query
                .fetch_one(database)
                .await
                .ok()
                .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
                .map(|count| count.max(0) as u64)
        }
        PoolWrapper::Mysql(database) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg.clone());
            }
            query
                .fetch_one(database)
                .await
                .ok()
                .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
                .map(|count| count.max(0) as u64)
        }
        PoolWrapper::Postgres(database) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg.clone());
            }
            query
                .fetch_one(database)
                .await
                .ok()
                .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
                .map(|count| count.max(0) as u64)
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => None,
    }
}

async fn table_metadata_counts(pool: &PoolWrapper, table_name: &str) -> (u64, u64) {
    let (schema, table) = split_table_name(table_name);
    match pool {
        PoolWrapper::Sqlite(database) => {
            let trigger_count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?",
            )
            .bind(table)
            .fetch_one(database)
            .await
            .unwrap_or(0)
            .max(0) as u64;
            let foreign_keys = sqlx::query(&format!(
                "PRAGMA foreign_key_list({})",
                escape_identifier(table, "sqlite")
            ))
            .fetch_all(database)
            .await
            .map(|rows| rows.len() as u64)
            .unwrap_or(0);
            (foreign_keys, trigger_count)
        }
        PoolWrapper::Mysql(database) => {
            let constraint_count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM information_schema.table_constraints WHERE constraint_schema = DATABASE() AND table_name = ?",
            )
            .bind(table)
            .fetch_one(database)
            .await
            .unwrap_or(0)
            .max(0) as u64;
            let trigger_count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM information_schema.triggers WHERE trigger_schema = DATABASE() AND event_object_table = ?",
            )
            .bind(table)
            .fetch_one(database)
            .await
            .unwrap_or(0)
            .max(0) as u64;
            (constraint_count, trigger_count)
        }
        PoolWrapper::Postgres(database) => {
            let constraint_count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM information_schema.table_constraints WHERE table_schema = $1 AND table_name = $2",
            )
            .bind(schema)
            .bind(table)
            .fetch_one(database)
            .await
            .unwrap_or(0)
            .max(0) as u64;
            let trigger_count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM information_schema.triggers WHERE event_object_schema = $1 AND event_object_table = $2",
            )
            .bind(schema)
            .bind(table)
            .fetch_one(database)
            .await
            .unwrap_or(0)
            .max(0) as u64;
            (constraint_count, trigger_count)
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => (0, 0),
    }
}

fn build_update_query(
    db_type: &str,
    table: &str,
    identifier: &RowIdentifier,
    updates: &Vec<CellUpdate>,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> Result<(String, Vec<Option<String>>), String> {
    validate_table_name(table)?;
    validate_identifier_payload(identifier)?;
    if updates.is_empty() || updates.len() > 256 {
        return Err("An update must contain between 1 and 256 columns".to_string());
    }

    let mut set_clauses = Vec::new();
    let mut args = Vec::new();
    let mut placeholder_idx = 1usize;

    for update in updates {
        let placeholder = if db_type == "postgres" {
            let cast = get_postgres_cast(update.column.trim(), pg_types);
            format!("${}{}", placeholder_idx, cast)
        } else {
            "?".to_string()
        };
        placeholder_idx += 1;
        set_clauses.push(format!(
            "{} = {}",
            escape_identifier(update.column.trim(), db_type),
            placeholder
        ));
        args.push(update.value.clone());
    }

    let mut where_clauses = Vec::new();
    for (i, col) in identifier.columns.iter().enumerate() {
        let val = &identifier.values[i];
        if val.is_none() {
            where_clauses.push(format!(
                "{} IS NULL",
                escape_identifier(col.trim(), db_type)
            ));
        } else {
            let placeholder = if db_type == "postgres" {
                let cast = get_postgres_cast(col.trim(), pg_types);
                format!("${}{}", placeholder_idx, cast)
            } else {
                "?".to_string()
            };
            placeholder_idx += 1;
            where_clauses.push(format!(
                "{} = {}",
                escape_identifier(col.trim(), db_type),
                placeholder
            ));
            args.push(val.clone());
        }
    }

    let sql = format!(
        "UPDATE {} SET {} WHERE {}",
        escape_identifier(table.trim(), db_type),
        set_clauses.join(", "),
        where_clauses.join(" AND ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

fn build_delete_query(
    db_type: &str,
    table: &str,
    identifier: &RowIdentifier,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> Result<(String, Vec<Option<String>>), String> {
    validate_table_name(table)?;
    validate_identifier_payload(identifier)?;
    let mut where_clauses = Vec::new();
    let mut args = Vec::new();
    let mut placeholder_idx = 1usize;

    for (i, col) in identifier.columns.iter().enumerate() {
        let val = &identifier.values[i];
        if val.is_none() {
            where_clauses.push(format!(
                "{} IS NULL",
                escape_identifier(col.trim(), db_type)
            ));
        } else {
            let placeholder = if db_type == "postgres" {
                let cast = get_postgres_cast(col.trim(), pg_types);
                format!("${}{}", placeholder_idx, cast)
            } else {
                "?".to_string()
            };
            placeholder_idx += 1;
            where_clauses.push(format!(
                "{} = {}",
                escape_identifier(col.trim(), db_type),
                placeholder
            ));
            args.push(val.clone());
        }
    }

    let sql = format!(
        "DELETE FROM {} WHERE {}",
        escape_identifier(table.trim(), db_type),
        where_clauses.join(" AND ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

fn build_insert_query(
    db_type: &str,
    table: &str,
    values: &std::collections::HashMap<String, Option<String>>,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> Result<(String, Vec<Option<String>>), String> {
    validate_table_name(table)?;
    if values.is_empty() || values.len() > 256 {
        return Err("An insert must contain between 1 and 256 columns".to_string());
    }
    let mut cols = Vec::new();
    let mut placeholders = Vec::new();
    let mut args = Vec::new();
    let mut placeholder_idx = 1usize;

    for (col, val) in values {
        if col.trim().is_empty() {
            return Err("Column names cannot be empty".to_string());
        }
        cols.push(escape_identifier(col.trim(), db_type));
        let placeholder = if db_type == "postgres" {
            let cast = get_postgres_cast(col.trim(), pg_types);
            format!("${}{}", placeholder_idx, cast)
        } else {
            "?".to_string()
        };
        placeholder_idx += 1;
        placeholders.push(placeholder);
        args.push(val.clone());
    }

    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        escape_identifier(table.trim(), db_type),
        cols.join(", "),
        placeholders.join(", ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

fn validate_table_name(table: &str) -> Result<(), String> {
    if table.trim().is_empty() || table.len() > 256 {
        return Err("Invalid table name".to_string());
    }
    Ok(())
}

fn validate_bound_values(values: &[Option<String>]) -> Result<(), String> {
    let mut total = 0usize;
    for value in values.iter().flatten() {
        if value.len() > 10 * 1024 * 1024 {
            return Err("A cell value exceeds the 10 MiB safety limit".to_string());
        }
        total = total.saturating_add(value.len());
    }
    if total > 20 * 1024 * 1024 {
        return Err("The request exceeds the 20 MiB safety limit".to_string());
    }
    Ok(())
}

fn validate_identifier_payload(identifier: &RowIdentifier) -> Result<(), String> {
    if identifier.columns.is_empty()
        || identifier.columns.len() > 64
        || identifier.columns.len() != identifier.values.len()
    {
        return Err("Invalid row identifier".to_string());
    }
    if identifier
        .columns
        .iter()
        .any(|column| column.trim().is_empty() || column.len() > 256)
    {
        return Err("Identifier column names cannot be empty".to_string());
    }
    Ok(())
}

#[command]
pub async fn update_record(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
    updates: Vec<CellUpdate>,
) -> Result<u64, String> {
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let db_type = pool.engine_name();

    let pg_types = if let PoolWrapper::Postgres(p) = &pool {
        Some(get_postgres_column_types(p, &table_name).await)
    } else {
        None
    };

    let (sql, args) = build_update_query(
        db_type,
        &table_name,
        &identifier,
        &updates,
        pg_types.as_ref(),
    )?;

    let rows_affected = match pool {
        PoolWrapper::Sqlite(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mysql(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Postgres(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            return Err("Grid writes are not available for this database engine yet".to_string())
        }
    };

    Ok(rows_affected)
}

#[command]
pub async fn delete_record(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
) -> Result<u64, String> {
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = pool.engine_name();

    let pg_types = if let PoolWrapper::Postgres(p) = &pool {
        Some(get_postgres_column_types(p, &table_name).await)
    } else {
        None
    };

    let (sql, args) = build_delete_query(db_type, &table_name, &identifier, pg_types.as_ref())?;

    let rows_affected = match pool {
        PoolWrapper::Sqlite(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mysql(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Postgres(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            return Err("Grid writes are not available for this database engine yet".to_string())
        }
    };

    Ok(rows_affected)
}

#[command]
pub async fn insert_record(
    state: State<'_, AppState>,
    connection_string: String,
    table_name: String,
    values: std::collections::HashMap<String, Option<String>>,
) -> Result<u64, String> {
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = pool.engine_name();

    let pg_types = if let PoolWrapper::Postgres(p) = &pool {
        Some(get_postgres_column_types(p, &table_name).await)
    } else {
        None
    };

    let (sql, args) = build_insert_query(db_type, &table_name, &values, pg_types.as_ref())?;

    let rows_affected = match pool {
        PoolWrapper::Sqlite(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mysql(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Postgres(p) => {
            let mut query = sqlx::query(&sql);
            for arg in args {
                query = query.bind(arg);
            }
            let res = query.execute(&p).await.map_err(|e| e.to_string())?;
            res.rows_affected()
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            return Err("Grid writes are not available for this database engine yet".to_string())
        }
    };

    Ok(rows_affected)
}

#[command]
pub async fn preview_batch_changes(
    state: State<'_, AppState>,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: String,
) -> Result<ChangeImpactPreview, String> {
    validate_batch(&changes)?;
    let cancelled = state.start_cancellable_operation(&operation_id)?;
    let _guard = OperationGuard {
        state: state.inner(),
        id: Some(operation_id),
    };
    let preview_timeout_seconds = crate::db::get_session_policy(&state, &connection_string)?
        .query_timeout_seconds
        .clamp(1, 60);
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = pool.engine_name();

    let mut schema_cache: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut operations = Vec::with_capacity(changes.len());
    let mut affected_row_estimate = 0u64;
    let mut estimate_is_snapshot = true;
    let mut insert_count = 0usize;
    let mut update_count = 0usize;
    let mut delete_count = 0usize;

    for change in &changes {
        operation_cancelled(&cancelled)?;
        let pg_types = if let PoolWrapper::Postgres(database) = &pool {
            if !schema_cache.contains_key(&change.table_name) {
                schema_cache.insert(
                    change.table_name.clone(),
                    get_postgres_column_types(database, &change.table_name).await,
                );
            }
            schema_cache.get(&change.table_name)
        } else {
            None
        };

        let (sql, args, estimate_query) = match change.operation.as_str() {
            "UPDATE" => {
                update_count += 1;
                let identifier = change
                    .identifier
                    .as_ref()
                    .ok_or_else(|| "Invalid UPDATE payload".to_string())?;
                let updates = change
                    .updates
                    .as_ref()
                    .ok_or_else(|| "Invalid UPDATE payload".to_string())?;
                let operation =
                    build_update_query(db_type, &change.table_name, identifier, updates, pg_types)?;
                let estimate =
                    build_delete_query(db_type, &change.table_name, identifier, pg_types)?;
                (operation.0, operation.1, Some(estimate))
            }
            "DELETE" => {
                delete_count += 1;
                let identifier = change
                    .identifier
                    .as_ref()
                    .ok_or_else(|| "Invalid DELETE payload".to_string())?;
                let operation =
                    build_delete_query(db_type, &change.table_name, identifier, pg_types)?;
                (operation.0.clone(), operation.1.clone(), Some(operation))
            }
            "INSERT" => {
                insert_count += 1;
                affected_row_estimate = affected_row_estimate.saturating_add(1);
                let values = change
                    .insert_values
                    .as_ref()
                    .ok_or_else(|| "Invalid INSERT payload".to_string())?;
                let operation = build_insert_query(db_type, &change.table_name, values, pg_types)?;
                (operation.0, operation.1, None)
            }
            _ => return Err("Unknown batch operation".to_string()),
        };

        if let Some((delete_sql, estimate_args)) = estimate_query {
            if let Ok(Some(count)) = tokio::time::timeout(
                Duration::from_secs(preview_timeout_seconds),
                count_target_rows(&pool, &delete_sql, &estimate_args),
            )
            .await
            {
                affected_row_estimate = affected_row_estimate.saturating_add(count);
            } else {
                estimate_is_snapshot = false;
            }
        }
        operations.push(PreviewOperation {
            operation: change.operation.clone(),
            parameterized_sql: sql,
            parameter_count: args.len(),
        });
    }

    let tables: HashSet<&str> = changes
        .iter()
        .map(|change| change.table_name.as_str())
        .collect();
    let mut constraint_count = 0u64;
    let mut trigger_count = 0u64;
    for table in tables {
        operation_cancelled(&cancelled)?;
        let (constraints, triggers) = tokio::time::timeout(
            Duration::from_secs(preview_timeout_seconds.min(10)),
            table_metadata_counts(&pool, table),
        )
        .await
        .unwrap_or_default();
        constraint_count = constraint_count.saturating_add(constraints);
        trigger_count = trigger_count.saturating_add(triggers);
    }

    let lock_risk =
        if delete_count > 0 && affected_row_estimate >= 1_000 || affected_row_estimate >= 10_000 {
            "high"
        } else if update_count + delete_count > 0 || trigger_count > 0 {
            "medium"
        } else {
            "low"
        };
    let limitations = match db_type {
        "sqlite" => vec![
            "SQLite serializes writes; another writer can block this transaction.".to_string(),
            "Constraint count covers foreign keys; CHECK constraints are not separately counted."
                .to_string(),
        ],
        "mysql" => vec![
            "Row estimates are a point-in-time COUNT and can change before commit.".to_string(),
            "Transactional rollback depends on the target tables using a transactional engine."
                .to_string(),
        ],
        _ => vec![
            "Row estimates are a point-in-time COUNT and can change before commit.".to_string(),
            "Triggers may modify additional rows not included in the estimate.".to_string(),
        ],
    };

    Ok(ChangeImpactPreview {
        change_count: changes.len(),
        insert_count,
        update_count,
        delete_count,
        affected_row_estimate,
        estimate_is_snapshot,
        constraint_count,
        trigger_count,
        transaction_boundary: "All row changes in this batch use one transaction and commit together."
            .to_string(),
        lock_risk: lock_risk.to_string(),
        cancellation_behavior: "Cancellation is checked between statements; cancelling before commit rolls back the entire active batch. A database call already in progress may finish before cancellation is observed."
            .to_string(),
        operations,
        limitations,
    })
}

#[command]
pub fn cancel_change_operation(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<(), String> {
    if state.cancel_operation(&operation_id)? {
        Ok(())
    } else {
        Err("Operation is no longer active".to_string())
    }
}

#[command]
pub async fn apply_batch_changes(
    state: State<'_, AppState>,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: Option<String>,
) -> Result<u64, String> {
    validate_batch(&changes)?;
    let cancelled = match &operation_id {
        Some(id) => state.start_cancellable_operation(id)?,
        None => Arc::new(AtomicBool::new(false)),
    };
    let _guard = OperationGuard {
        state: state.inner(),
        id: operation_id,
    };
    let pool = crate::db::get_write_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = pool.engine_name();

    // Transactional Execution
    match pool {
        PoolWrapper::Sqlite(p) => {
            let mut tx = p.begin().await.map_err(|e| e.to_string())?;
            let mut total_affected = 0;

            for change in changes {
                operation_cancelled(&cancelled)?;
                let (sql, args) = match change.operation.as_str() {
                    "UPDATE" => {
                        if change.identifier.is_none() || change.updates.is_none() {
                            return Err(format!(
                                "Invalid UPDATE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_update_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            change.updates.as_ref().unwrap(),
                            None,
                        )?
                    }
                    "DELETE" => {
                        if change.identifier.is_none() {
                            return Err(format!(
                                "Invalid DELETE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_delete_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            None,
                        )?
                    }
                    "INSERT" => {
                        if change.insert_values.is_none() {
                            return Err(format!(
                                "Invalid INSERT payload for table {}",
                                change.table_name
                            ));
                        }
                        build_insert_query(
                            db_type,
                            &change.table_name,
                            change.insert_values.as_ref().unwrap(),
                            None,
                        )?
                    }
                    _ => return Err(format!("Unknown operation: {}", change.operation)),
                };

                // Execute in transaction
                let mut query = sqlx::query(&sql);
                for arg in args {
                    query = query.bind(arg);
                }

                let res = query.execute(&mut *tx).await.map_err(|e| e.to_string())?;
                total_affected += res.rows_affected();
            }

            operation_cancelled(&cancelled)?;
            tx.commit().await.map_err(|e: sqlx::Error| e.to_string())?;
            Ok(total_affected)
        }
        PoolWrapper::Mysql(p) => {
            let mut tx = p.begin().await.map_err(|e| e.to_string())?;
            let mut total_affected = 0;

            for change in changes {
                operation_cancelled(&cancelled)?;
                let (sql, args) = match change.operation.as_str() {
                    "UPDATE" => {
                        if change.identifier.is_none() || change.updates.is_none() {
                            return Err(format!(
                                "Invalid UPDATE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_update_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            change.updates.as_ref().unwrap(),
                            None,
                        )?
                    }
                    "DELETE" => {
                        if change.identifier.is_none() {
                            return Err(format!(
                                "Invalid DELETE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_delete_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            None,
                        )?
                    }
                    "INSERT" => {
                        if change.insert_values.is_none() {
                            return Err(format!(
                                "Invalid INSERT payload for table {}",
                                change.table_name
                            ));
                        }
                        build_insert_query(
                            db_type,
                            &change.table_name,
                            change.insert_values.as_ref().unwrap(),
                            None,
                        )?
                    }
                    _ => return Err(format!("Unknown operation: {}", change.operation)),
                };

                let mut query = sqlx::query(&sql);
                for arg in args {
                    query = query.bind(arg);
                }

                let res = query.execute(&mut *tx).await.map_err(|e| e.to_string())?;
                total_affected += res.rows_affected();
            }

            operation_cancelled(&cancelled)?;
            tx.commit().await.map_err(|e: sqlx::Error| e.to_string())?;
            Ok(total_affected)
        }
        PoolWrapper::Postgres(p) => {
            let mut tx = p.begin().await.map_err(|e| e.to_string())?;
            let mut total_affected = 0;

            // Cache for table schemas to minimize queries
            let mut schema_cache: std::collections::HashMap<
                String,
                std::collections::HashMap<String, String>,
            > = std::collections::HashMap::new();

            for change in changes {
                operation_cancelled(&cancelled)?;
                // Fetch schema if not in cache
                if !schema_cache.contains_key(&change.table_name) {
                    let map = get_postgres_column_types(&p, &change.table_name).await;
                    schema_cache.insert(change.table_name.clone(), map);
                }
                let pg_types = schema_cache.get(&change.table_name);

                let (sql, args) = match change.operation.as_str() {
                    "UPDATE" => {
                        if change.identifier.is_none() || change.updates.is_none() {
                            return Err(format!(
                                "Invalid UPDATE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_update_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            change.updates.as_ref().unwrap(),
                            pg_types,
                        )?
                    }
                    "DELETE" => {
                        if change.identifier.is_none() {
                            return Err(format!(
                                "Invalid DELETE payload for table {}",
                                change.table_name
                            ));
                        }
                        build_delete_query(
                            db_type,
                            &change.table_name,
                            change.identifier.as_ref().unwrap(),
                            pg_types,
                        )?
                    }
                    "INSERT" => {
                        if change.insert_values.is_none() {
                            return Err(format!(
                                "Invalid INSERT payload for table {}",
                                change.table_name
                            ));
                        }
                        build_insert_query(
                            db_type,
                            &change.table_name,
                            change.insert_values.as_ref().unwrap(),
                            pg_types,
                        )?
                    }
                    _ => return Err(format!("Unknown operation: {}", change.operation)),
                };

                let mut query = sqlx::query(&sql);
                for arg in args {
                    query = query.bind(arg);
                }

                let res = query.execute(&mut *tx).await.map_err(|e| e.to_string())?;
                total_affected += res.rows_affected();
            }

            operation_cancelled(&cancelled)?;
            tx.commit().await.map_err(|e: sqlx::Error| e.to_string())?;
            Ok(total_affected)
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => Err(
            "Transactional grid changes are not available for this database engine yet".to_string(),
        ),
    }
}
async fn get_postgres_column_types(
    pool: &sqlx::PgPool,
    table_name: &str,
) -> std::collections::HashMap<String, String> {
    let (schema, table) = if let Some((s, t)) = table_name.split_once('.') {
        (s.trim_matches('"'), t.trim_matches('"'))
    } else {
        ("public", table_name.trim_matches('"'))
    };

    let q = "SELECT column_name::TEXT, udt_name::TEXT FROM information_schema.columns WHERE table_schema = $1 AND table_name = $2";
    let rows = sqlx::query(q)
        .bind(schema)
        .bind(table)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    let mut map = std::collections::HashMap::new();
    for row in rows {
        let name: String = row.get("column_name");
        let type_name: String = row.get("udt_name");
        map.insert(name, type_name);
    }
    map
}

fn get_postgres_cast(
    col_name: &str,
    type_map: Option<&std::collections::HashMap<String, String>>,
) -> String {
    if let Some(map) = type_map {
        if let Some(type_name) = map.get(col_name) {
            return match type_name.as_str() {
                "int4" | "int2" => "::integer".to_string(),
                "int8" => "::bigint".to_string(),
                "bool" => "::boolean".to_string(),
                "numeric" | "float4" | "float8" => "::numeric".to_string(),
                "uuid" => "::uuid".to_string(),
                "json" | "jsonb" => format!("::{}", type_name),
                "timestamp" | "timestamptz" | "date" | "time" | "timetz" => {
                    format!("::{}", type_name)
                }
                "bytea" => "::bytea".to_string(),
                _ => String::new(),
            };
        }
    }
    String::new()
}
