use crate::db::PoolWrapper;
use crate::features::engines::Engine;
use crate::utils::escape_identifier;
use crate::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::db::AppState;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowIdentifier {
    pub columns: Vec<String>,
    pub values: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellUpdate {
    pub column: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

pub struct OperationGuard<'a> {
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

pub fn operation_cancelled(cancelled: &AtomicBool) -> CoreResult<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(CoreError::cancelled(
            "Operation cancelled; the active transaction was rolled back",
        ))
    } else {
        Ok(())
    }
}

macro_rules! bound_query {
    ($sql:expr, $args:expr) => {{
        let mut query = sqlx::query(crate::db::dynamic_sql($sql));
        for arg in $args.iter() {
            query = query.bind(arg.clone());
        }
        query
    }};
}

pub enum ChangeOp<'a> {
    Update {
        identifier: &'a RowIdentifier,
        updates: &'a Vec<CellUpdate>,
    },
    Delete {
        identifier: &'a RowIdentifier,
    },
    Insert {
        values: &'a HashMap<String, Option<String>>,
    },
}

pub fn parse_change(change: &BatchChange) -> CoreResult<ChangeOp<'_>> {
    let invalid = || {
        format!(
            "Invalid {} payload for table {}",
            change.operation, change.table_name
        )
    };
    match change.operation.as_str() {
        "UPDATE" => Ok(ChangeOp::Update {
            identifier: change.identifier.as_ref().ok_or_else(invalid)?,
            updates: change.updates.as_ref().ok_or_else(invalid)?,
        }),
        "DELETE" => Ok(ChangeOp::Delete {
            identifier: change.identifier.as_ref().ok_or_else(invalid)?,
        }),
        "INSERT" => Ok(ChangeOp::Insert {
            values: change.insert_values.as_ref().ok_or_else(invalid)?,
        }),
        _ => Err(CoreError::invalid(format!(
            "Unknown operation: {}",
            change.operation
        ))),
    }
}

pub fn change_sql(
    engine: Engine,
    table: &str,
    op: &ChangeOp<'_>,
    pg_types: Option<&HashMap<String, String>>,
) -> CoreResult<(String, Vec<Option<String>>)> {
    match op {
        ChangeOp::Update {
            identifier,
            updates,
        } => build_update_query(engine, table, identifier, updates, pg_types),
        ChangeOp::Delete { identifier } => build_delete_query(engine, table, identifier, pg_types),
        ChangeOp::Insert { values } => build_insert_query(engine, table, values, pg_types),
    }
}

pub async fn cached_postgres_types<'c>(
    pool: &PoolWrapper,
    cache: &'c mut HashMap<String, HashMap<String, String>>,
    table: &str,
) -> Option<&'c HashMap<String, String>> {
    let PoolWrapper::Postgres(database) = pool else {
        return None;
    };
    if !cache.contains_key(table) {
        cache.insert(
            table.to_string(),
            get_postgres_column_types(database, table).await,
        );
    }
    cache.get(table)
}

/// Most grid changes applied (or retried) in one batch.
pub const MAX_BATCH_CHANGES: usize = 1_000;

pub fn validate_batch(changes: &[BatchChange]) -> CoreResult<()> {
    if changes.is_empty() || changes.len() > MAX_BATCH_CHANGES {
        return Err(CoreError::invalid(
            "A batch must contain between 1 and 1000 changes",
        ));
    }
    Ok(())
}

pub fn split_table_name(table_name: &str) -> (&str, &str) {
    table_name
        .split_once('.')
        .map(|(schema, table)| (schema.trim_matches('"'), table.trim_matches('"')))
        .unwrap_or(("public", table_name.trim_matches('"')))
}

pub async fn count_target_rows(
    pool: &PoolWrapper,
    delete_sql: &str,
    args: &[Option<String>],
) -> Option<u64> {
    let sql = delete_sql.replacen("DELETE FROM ", "SELECT COUNT(*) AS impact_count FROM ", 1);
    match pool {
        PoolWrapper::Sqlite(database) => bound_query!(&sql, args)
            .fetch_one(database)
            .await
            .ok()
            .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
            .map(|count| count.max(0) as u64),
        PoolWrapper::Mysql(database) => bound_query!(&sql, args)
            .fetch_one(database)
            .await
            .ok()
            .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
            .map(|count| count.max(0) as u64),
        PoolWrapper::Postgres(database) => bound_query!(&sql, args)
            .fetch_one(database)
            .await
            .ok()
            .and_then(|row| row.try_get::<i64, _>("impact_count").ok())
            .map(|count| count.max(0) as u64),
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => None,
    }
}

pub async fn table_metadata_counts(pool: &PoolWrapper, table_name: &str) -> (u64, u64) {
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
            let foreign_keys = sqlx::query(crate::db::dynamic_sql(format!(
                "PRAGMA foreign_key_list({})",
                escape_identifier(table, Engine::Sqlite)
            )))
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

pub fn build_update_query(
    engine: Engine,
    table: &str,
    identifier: &RowIdentifier,
    updates: &Vec<CellUpdate>,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> CoreResult<(String, Vec<Option<String>>)> {
    validate_table_name(table)?;
    validate_identifier_payload(identifier)?;
    if updates.is_empty() || updates.len() > 256 {
        return Err(CoreError::invalid(
            "An update must contain between 1 and 256 columns",
        ));
    }

    let mut set_clauses = Vec::new();
    let mut args = Vec::new();
    let mut placeholder_idx = 1usize;

    for update in updates {
        let placeholder = if engine == Engine::Postgres {
            let cast = get_postgres_cast(update.column.trim(), pg_types);
            format!("${}{}", placeholder_idx, cast)
        } else {
            "?".to_string()
        };
        placeholder_idx += 1;
        set_clauses.push(format!(
            "{} = {}",
            escape_identifier(update.column.trim(), engine),
            placeholder
        ));
        args.push(update.value.clone());
    }

    let mut where_clauses = Vec::new();
    for (i, col) in identifier.columns.iter().enumerate() {
        let val = &identifier.values[i];
        if val.is_none() {
            where_clauses.push(format!("{} IS NULL", escape_identifier(col.trim(), engine)));
        } else {
            let placeholder = if engine == Engine::Postgres {
                let cast = get_postgres_cast(col.trim(), pg_types);
                format!("${}{}", placeholder_idx, cast)
            } else {
                "?".to_string()
            };
            placeholder_idx += 1;
            where_clauses.push(format!(
                "{} = {}",
                escape_identifier(col.trim(), engine),
                placeholder
            ));
            args.push(val.clone());
        }
    }

    let sql = format!(
        "UPDATE {} SET {} WHERE {}",
        escape_identifier(table.trim(), engine),
        set_clauses.join(", "),
        where_clauses.join(" AND ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

pub fn build_delete_query(
    engine: Engine,
    table: &str,
    identifier: &RowIdentifier,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> CoreResult<(String, Vec<Option<String>>)> {
    validate_table_name(table)?;
    validate_identifier_payload(identifier)?;
    let mut where_clauses = Vec::new();
    let mut args = Vec::new();
    let mut placeholder_idx = 1usize;

    for (i, col) in identifier.columns.iter().enumerate() {
        let val = &identifier.values[i];
        if val.is_none() {
            where_clauses.push(format!("{} IS NULL", escape_identifier(col.trim(), engine)));
        } else {
            let placeholder = if engine == Engine::Postgres {
                let cast = get_postgres_cast(col.trim(), pg_types);
                format!("${}{}", placeholder_idx, cast)
            } else {
                "?".to_string()
            };
            placeholder_idx += 1;
            where_clauses.push(format!(
                "{} = {}",
                escape_identifier(col.trim(), engine),
                placeholder
            ));
            args.push(val.clone());
        }
    }

    let sql = format!(
        "DELETE FROM {} WHERE {}",
        escape_identifier(table.trim(), engine),
        where_clauses.join(" AND ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

pub fn build_insert_query(
    engine: Engine,
    table: &str,
    values: &std::collections::HashMap<String, Option<String>>,
    pg_types: Option<&std::collections::HashMap<String, String>>,
) -> CoreResult<(String, Vec<Option<String>>)> {
    validate_table_name(table)?;
    if values.is_empty() || values.len() > 256 {
        return Err(CoreError::invalid(
            "An insert must contain between 1 and 256 columns",
        ));
    }
    if values.keys().any(|col| col.trim().is_empty()) {
        return Err(CoreError::invalid("Column names cannot be empty"));
    }
    let mut cols = Vec::new();
    let mut placeholders = Vec::new();
    let mut args = Vec::new();

    // Columns left empty are omitted, so the server fills them from their defaults: identity /
    // SERIAL keys get their next value (an explicit NULL would fail on Postgres), and a column
    // without a default still becomes NULL.
    let mut given: Vec<(&String, &Option<String>)> =
        values.iter().filter(|(_, val)| val.is_some()).collect();
    given.sort_by(|a, b| a.0.cmp(b.0));
    if given.is_empty() {
        let table = escape_identifier(table.trim(), engine);
        return Ok((
            match engine {
                Engine::Mysql => format!("INSERT INTO {table} () VALUES ()"),
                _ => format!("INSERT INTO {table} DEFAULT VALUES"),
            },
            Vec::new(),
        ));
    }

    for (placeholder_idx, (col, val)) in (1usize..).zip(given) {
        cols.push(escape_identifier(col.trim(), engine));
        let placeholder = if engine == Engine::Postgres {
            let cast = get_postgres_cast(col.trim(), pg_types);
            format!("${}{}", placeholder_idx, cast)
        } else {
            "?".to_string()
        };
        placeholders.push(placeholder);
        args.push(val.clone());
    }

    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        escape_identifier(table.trim(), engine),
        cols.join(", "),
        placeholders.join(", ")
    );

    validate_bound_values(&args)?;
    Ok((sql, args))
}

pub fn validate_table_name(table: &str) -> CoreResult<()> {
    if table.trim().is_empty() || table.len() > 256 {
        return Err(CoreError::invalid("Invalid table name"));
    }
    Ok(())
}

pub fn validate_bound_values(values: &[Option<String>]) -> CoreResult<()> {
    let mut total = 0usize;
    for value in values.iter().flatten() {
        if value.len() > 10 * 1024 * 1024 {
            return Err(CoreError::invalid(
                "A cell value exceeds the 10 MiB safety limit",
            ));
        }
        total = total.saturating_add(value.len());
    }
    if total > 20 * 1024 * 1024 {
        return Err(CoreError::invalid(
            "The request exceeds the 20 MiB safety limit",
        ));
    }
    Ok(())
}

pub fn validate_identifier_payload(identifier: &RowIdentifier) -> CoreResult<()> {
    if identifier.columns.is_empty()
        || identifier.columns.len() > 64
        || identifier.columns.len() != identifier.values.len()
    {
        return Err(CoreError::invalid("Invalid row identifier"));
    }
    if identifier
        .columns
        .iter()
        .any(|column| column.trim().is_empty() || column.len() > 256)
    {
        return Err(CoreError::invalid(
            "Identifier column names cannot be empty",
        ));
    }
    Ok(())
}

pub async fn update_record(
    state: &AppState,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
    updates: Vec<CellUpdate>,
) -> CoreResult<u64> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let mut cache = HashMap::new();
    let pg_types = cached_postgres_types(&pool, &mut cache, &table_name).await;
    let (sql, args) =
        build_update_query(pool.engine(), &table_name, &identifier, &updates, pg_types)?;
    pool.execute(&sql, &args).await
}

pub async fn delete_record(
    state: &AppState,
    connection_string: String,
    table_name: String,
    identifier: RowIdentifier,
) -> CoreResult<u64> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let mut cache = HashMap::new();
    let pg_types = cached_postgres_types(&pool, &mut cache, &table_name).await;
    let (sql, args) = build_delete_query(pool.engine(), &table_name, &identifier, pg_types)?;
    pool.execute(&sql, &args).await
}

pub async fn preview_batch_changes(
    state: &AppState,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: String,
) -> CoreResult<ChangeImpactPreview> {
    validate_batch(&changes)?;
    let cancelled = state.start_cancellable_operation(&operation_id)?;
    let _guard = OperationGuard {
        state,
        id: Some(operation_id),
    };
    let preview_timeout_seconds = crate::db::get_session_policy(state, &connection_string)?
        .query_timeout_seconds
        .clamp(1, 60);
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let engine = pool.engine();

    let mut schema_cache: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut operations = Vec::with_capacity(changes.len());
    let mut affected_row_estimate = 0u64;
    let mut estimate_is_snapshot = true;
    let mut insert_count = 0usize;
    let mut update_count = 0usize;
    let mut delete_count = 0usize;

    for change in &changes {
        operation_cancelled(&cancelled)?;
        let op = parse_change(change)?;
        let pg_types = cached_postgres_types(&pool, &mut schema_cache, &change.table_name).await;
        let (sql, args) = change_sql(engine, &change.table_name, &op, pg_types)?;
        // Rows an UPDATE or DELETE would touch are counted with the matching DELETE's WHERE clause.
        let estimate_query = match op {
            ChangeOp::Update { identifier, .. } => {
                update_count += 1;
                Some(build_delete_query(
                    engine,
                    &change.table_name,
                    identifier,
                    pg_types,
                )?)
            }
            ChangeOp::Delete { .. } => {
                delete_count += 1;
                Some((sql.clone(), args.clone()))
            }
            ChangeOp::Insert { .. } => {
                insert_count += 1;
                affected_row_estimate = affected_row_estimate.saturating_add(1);
                None
            }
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
    let limitations = match engine {
        Engine::Sqlite => vec![
            "SQLite serializes writes; another writer can block this transaction.".to_string(),
            "Constraint count covers foreign keys; CHECK constraints are not separately counted."
                .to_string(),
        ],
        Engine::Mysql => vec![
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

pub fn cancel_change_operation(state: &AppState, operation_id: String) -> CoreResult<()> {
    if state.cancel_operation(&operation_id)? {
        Ok(())
    } else {
        Err(CoreError::not_found("Operation is no longer active"))
    }
}

pub async fn apply_batch_changes(
    state: &AppState,
    connection_string: String,
    changes: Vec<BatchChange>,
    operation_id: Option<String>,
) -> CoreResult<u64> {
    validate_batch(&changes)?;
    let cancelled = match &operation_id {
        Some(id) => state.start_cancellable_operation(id)?,
        None => Arc::new(AtomicBool::new(false)),
    };
    let _guard = OperationGuard {
        state,
        id: operation_id,
    };
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let engine = pool.engine();

    // Build and validate every statement before opening the transaction, so a malformed change
    // fails without touching the database.
    let mut schema_cache = HashMap::new();
    let mut statements = Vec::with_capacity(changes.len());
    for change in &changes {
        operation_cancelled(&cancelled)?;
        let op = parse_change(change)?;
        let pg_types = cached_postgres_types(&pool, &mut schema_cache, &change.table_name).await;
        statements.push(change_sql(engine, &change.table_name, &op, pg_types)?);
    }

    macro_rules! apply_in_transaction {
        ($database:expr) => {{
            let mut tx = $database.begin().await.map_err(CoreError::from)?;
            let mut total_affected = 0u64;
            for (sql, args) in &statements {
                operation_cancelled(&cancelled)?;
                total_affected += bound_query!(sql.as_str(), args)
                    .execute(&mut *tx)
                    .await
                    .map_err(CoreError::from)?
                    .rows_affected();
            }
            operation_cancelled(&cancelled)?;
            tx.commit().await.map_err(CoreError::from)?;
            Ok(total_affected)
        }};
    }

    match &pool {
        PoolWrapper::Sqlite(database) => apply_in_transaction!(database),
        PoolWrapper::Mysql(database) => apply_in_transaction!(database),
        PoolWrapper::Postgres(database) => apply_in_transaction!(database),
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => Err(CoreError::not_supported(
            "Transactional grid changes are not available for this database engine yet",
        )),
    }
}

/// Result of one statement in [`retry_without_fk_checks`].
#[derive(Debug, serde::Serialize)]
pub struct RetryOutcome {
    pub sql: String,
    pub rows_affected: Option<u64>,
    pub error: Option<String>,
}

/// Each retry statement must be exactly one statement, so a retry cannot smuggle in more SQL.
pub fn validate_retry_statements(statements: &[String]) -> CoreResult<()> {
    use crate::services::sql_split::{split_statements, SplitOptions};
    if statements.is_empty() {
        return Err(CoreError::not_found("There is nothing to retry"));
    }
    if statements.len() > MAX_BATCH_CHANGES {
        return Err(CoreError::invalid(format!(
            "Retry is limited to {MAX_BATCH_CHANGES} statements"
        )));
    }
    for sql in statements {
        if split_statements(sql, SplitOptions::for_engine(Engine::Mysql)).len() != 1 {
            return Err(CoreError::invalid(
                "Each retried change must be a single SQL statement",
            ));
        }
    }
    Ok(())
}

/// Re-runs failed changes with `FOREIGN_KEY_CHECKS=0` on **one** MySQL connection and restores the
/// setting afterwards, even when a statement fails. (Running the `SET` and the statements as separate
/// pool calls would let them land on different connections, where the `SET` has no effect.)
pub async fn retry_without_fk_checks(
    state: &AppState,
    connection_string: String,
    statements: Vec<String>,
) -> CoreResult<Vec<RetryOutcome>> {
    validate_retry_statements(&statements)?;
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let PoolWrapper::Mysql(database) = &pool else {
        return Err(CoreError::not_supported(
            "Foreign key bypass is only supported for MySQL databases.",
        ));
    };
    // Detached from the pool: if re-enabling the checks fails, or this future is dropped part-way,
    // the connection is closed instead of going back to the pool with foreign key checks off.
    let mut connection = database.acquire().await.map_err(CoreError::from)?.detach();
    sqlx::query("SET FOREIGN_KEY_CHECKS=0")
        .execute(&mut connection)
        .await
        .map_err(CoreError::from)?;

    let mut outcomes = Vec::with_capacity(statements.len());
    for sql in statements {
        let result = sqlx::query(crate::db::dynamic_sql(&sql))
            .execute(&mut connection)
            .await;
        outcomes.push(match result {
            Ok(done) => RetryOutcome {
                sql,
                rows_affected: Some(done.rows_affected()),
                error: None,
            },
            Err(error) => RetryOutcome {
                sql,
                rows_affected: None,
                error: Some(error.to_string()),
            },
        });
    }

    let restored = sqlx::query("SET FOREIGN_KEY_CHECKS=1")
        .execute(&mut connection)
        .await;
    use sqlx::Connection as _;
    let _ = connection.close().await;
    restored.map_err(|e| {
        CoreError::from(e).context("Changes ran, but foreign key checks could not be re-enabled")
    })?;
    Ok(outcomes)
}

pub async fn get_postgres_column_types(
    pool: &sqlx::PgPool,
    table_name: &str,
) -> std::collections::HashMap<String, String> {
    let (schema, table) = if let Some((s, t)) = table_name.split_once('.') {
        (s.trim_matches('"'), t.trim_matches('"'))
    } else {
        ("public", table_name.trim_matches('"'))
    };

    let q = "SELECT column_name::TEXT, udt_name::TEXT FROM information_schema.columns WHERE table_schema = $1 AND table_name = $2";
    let rows = sqlx::query(crate::db::dynamic_sql(q))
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

pub fn get_postgres_cast(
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

#[cfg(test)]
mod retry_tests {
    use super::validate_retry_statements;

    #[test]
    fn retry_accepts_single_statements_only() {
        assert!(validate_retry_statements(&["DELETE FROM a WHERE id = 1".into()]).is_ok());
        assert!(validate_retry_statements(&["DELETE FROM a; DROP TABLE b".into()]).is_err());
        assert!(validate_retry_statements(&[]).is_err());
        assert!(validate_retry_statements(&["-- only a comment".into()]).is_err());
    }

    #[test]
    fn semicolons_inside_literals_do_not_count() {
        assert!(validate_retry_statements(&["UPDATE a SET n = 'x;y'".into()]).is_ok());
    }
}

#[cfg(test)]
mod insert_tests {
    use super::build_insert_query;
    use crate::features::engines::Engine;
    use std::collections::HashMap;

    fn values(pairs: &[(&str, Option<&str>)]) -> HashMap<String, Option<String>> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.map(str::to_string)))
            .collect()
    }

    #[test]
    fn empty_columns_are_left_to_their_defaults() {
        let (sql, args) = build_insert_query(
            Engine::Postgres,
            "users",
            &values(&[("id", None), ("name", Some("ann")), ("email", None)]),
            None,
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO \"users\" (\"name\") VALUES ($1)");
        assert_eq!(args, [Some("ann".to_string())]);

        let (sql, _) = build_insert_query(
            Engine::Mysql,
            "users",
            &values(&[("name", Some("a")), ("email", Some("b"))]),
            None,
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO `users` (`email`, `name`) VALUES (?, ?)");
    }

    #[test]
    fn a_row_with_nothing_filled_in_inserts_defaults() {
        let empty = values(&[("id", None), ("name", None)]);
        assert_eq!(
            build_insert_query(Engine::Postgres, "t", &empty, None)
                .unwrap()
                .0,
            "INSERT INTO \"t\" DEFAULT VALUES"
        );
        assert_eq!(
            build_insert_query(Engine::Sqlite, "t", &empty, None)
                .unwrap()
                .0,
            "INSERT INTO \"t\" DEFAULT VALUES"
        );
        assert_eq!(
            build_insert_query(Engine::Mysql, "t", &empty, None)
                .unwrap()
                .0,
            "INSERT INTO `t` () VALUES ()"
        );
        assert!(build_insert_query(Engine::Mysql, "t", &values(&[(" ", None)]), None).is_err());
    }
}
