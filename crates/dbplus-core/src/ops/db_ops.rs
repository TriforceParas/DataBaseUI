use crate::db::{AppState, PoolWrapper};
use crate::features::engines::Engine;
use crate::models::{ColumnSchema, QueryResult};
use crate::ops::filter::FilterGroup;
#[cfg(test)]
use crate::ops::filter::{FilterCondition, FilterNode};
use crate::services::cell_format;
use crate::services::ddl_sql;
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
use crate::{CoreError, CoreResult};
use futures_util::{StreamExt, TryStreamExt};
use serde::Serialize;
use sqlx::{Column, Row};

#[derive(Serialize, Clone, Debug)]
pub struct TableDataResponse {
    pub data: QueryResult,
    pub total_count: i64,
}

pub fn enforce_table_result_budget(
    data: &QueryResult,
    row_limit: usize,
    byte_limit: usize,
) -> CoreResult<()> {
    let mut rows = 0;
    let mut bytes = 0;
    account_query_result(data, &mut rows, &mut bytes, row_limit, byte_limit)
}

pub fn validate_table_page_request(
    page: i32,
    page_size: i32,
    maximum_page_size: usize,
) -> CoreResult<()> {
    if page < 1 || page_size < 1 || page_size as usize > maximum_page_size {
        return Err(CoreError::invalid(format!(
            "Page must be positive and page size must be between 1 and {maximum_page_size}"
        )));
    }
    Ok(())
}

pub const MAX_SCHEMA_IMPORT_FILES: usize = 1_000;

pub const MAX_SCHEMA_FILE_BYTES: u64 = 10 * 1024 * 1024;

pub fn mssql_datetime2(value: tiberius::time::DateTime2) -> Option<chrono::NaiveDateTime> {
    Some(
        cell_format::mssql_date(value.date().days())?.and_time(cell_format::mssql_time(
            value.time().increments(),
            value.time().scale(),
        )?),
    )
}

pub fn mssql_cell_to_string(value: &tiberius::ColumnData<'_>) -> String {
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
            format!(
                "0x{}",
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>()
            )
        }),
        ColumnData::Numeric(value) => value.map(|value| value.to_string()),
        ColumnData::Xml(value) => value.as_ref().map(|value| value.to_string()),
        ColumnData::DateTime(value) => value.map(|value| {
            cell_format::mssql_datetime(value.days(), value.seconds_fragments())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::SmallDateTime(value) => value.map(|value| {
            cell_format::mssql_smalldatetime(value.days(), value.seconds_fragments())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::Time(value) => value.map(|value| {
            cell_format::mssql_time(value.increments(), value.scale())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::Date(value) => value.map(|value| {
            cell_format::mssql_date(value.days())
                .map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::DateTime2(value) => value.map(|value| {
            mssql_datetime2(value).map_or_else(|| format!("{value:?}"), |v| v.to_string())
        }),
        ColumnData::DateTimeOffset(value) => value.map(|value| {
            mssql_datetime2(value.datetime2()).map_or_else(
                || format!("{value:?}"),
                |utc| cell_format::mssql_datetimeoffset(utc, value.offset()),
            )
        }),
    }
    .unwrap_or_else(|| "NULL".to_string())
}

pub fn mssql_rows_to_result(rows: Vec<tiberius::Row>) -> QueryResult {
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

pub fn oracle_select_result(
    connection: &oracle::Connection,
    statement: &str,
) -> CoreResult<QueryResult> {
    let result_set = connection
        .query(statement, &[])
        .map_err(|e| CoreError::from(e).with_message("Oracle query failed"))?;
    let columns = result_set
        .column_info()
        .iter()
        .map(|column| column.name().to_string())
        .collect();
    let mut result_rows = Vec::new();
    for row in result_set {
        let row = row.map_err(|_| CoreError::other("Failed to read an Oracle query row"))?;
        result_rows.push(row.sql_values().iter().map(ToString::to_string).collect());
    }
    Ok(QueryResult {
        columns,
        rows: result_rows,
    })
}

pub fn safe_export_filename(table_name: &str, index: usize) -> String {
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

/// Stops a statement still running on the server after the client stopped waiting for it:
/// `KILL QUERY` on MySQL / MariaDB, `pg_cancel_backend` on Postgres. Sent on another pooled
/// connection; best effort, bounded to five seconds.
async fn cancel_statement(pool: &PoolWrapper, server_id: i64) {
    let cancel = async {
        match pool {
            // The id is a number read from the server, so formatting it cannot inject SQL.
            PoolWrapper::Mysql(p) => {
                sqlx::query(crate::db::dynamic_sql(format!("KILL QUERY {server_id}")))
                    .execute(p)
                    .await
                    .map(|_| ())
            }
            PoolWrapper::Postgres(p) => sqlx::query("SELECT pg_cancel_backend($1)")
                .bind(server_id as i32)
                .execute(p)
                .await
                .map(|_| ()),
            _ => Ok(()),
        }
    };
    match tokio::time::timeout(std::time::Duration::from_secs(5), cancel).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("Could not cancel the timed-out statement: {error}"),
        Err(_) => log::warn!("Cancelling the timed-out statement timed out"),
    }
}

macro_rules! process_rows {
    ($rows:expr) => {{
        use crate::services::cell_format::CellText;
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
            let rows = $rows
                .iter()
                .map(|row| (0..columns.len()).map(|i| row.cell_text(i)).collect())
                .collect();
            QueryResult { columns, rows }
        }
    }};
}

pub async fn execute_query(
    state: &AppState,
    connection_string: String,
    query: String,
    budget_override_confirmation: Option<String>,
    safety_confirmation: Option<String>,
) -> CoreResult<Vec<QueryResult>> {
    if query.trim().is_empty() {
        return Err(CoreError::invalid("Query cannot be empty"));
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err(CoreError::invalid("Query exceeds the 5 MiB safety limit"));
    }
    let policy = crate::db::get_session_policy(state, &connection_string)?;
    let relaxed = match budget_override_confirmation.as_deref() {
        None => false,
        Some(QUERY_BUDGET_OVERRIDE_CONFIRMATION) => true,
        Some(_) => {
            return Err(CoreError::blocked(
                "The one-time query budget confirmation did not match",
            ))
        }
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
    let pool = crate::db::get_connection(state, &connection_string).await?;

    let engine = pool.engine();
    if policy.read_only && !is_read_only_query(&query, engine) {
        return Err(CoreError::blocked(
            "This connection is read-only; only explicitly read-only SQL statements are allowed"
                .to_string(),
        ));
    }
    if let Some(required) = query_safety_confirmation(&query, engine, &policy.environment) {
        if safety_confirmation.as_deref() != Some(required.phrase) {
            return Err(CoreError::blocked(format!(
                "QUERY_SAFETY_CONFIRMATION_REQUIRED|{}|{}",
                required.phrase, required.reason
            )));
        }
    }

    match pool {
        PoolWrapper::Mysql(p) => {
            let stmts = split_sql_statements(&query, Engine::Mysql);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err(CoreError::invalid(
                    "A query batch cannot exceed 100 statements",
                ));
            }
            // One connection for the whole script, so a statement still running when the
            // timeout fires can be stopped on the server by its connection id.
            let mut conn = p
                .acquire()
                .await
                .map_err(|e| CoreError::from(e).context("Query failed"))?;
            let connection_id: Option<u64> =
                sqlx::query_scalar("SELECT CAST(CONNECTION_ID() AS UNSIGNED)")
                    .fetch_one(&mut *conn)
                    .await
                    .ok();
            let outcome: Result<Vec<QueryResult>, Option<CoreError>> = async {
                let mut results = Vec::new();
                let (mut total_rows, mut total_bytes) = (0usize, 0usize);
                for stmt in stmts {
                    let rows = tokio::time::timeout(
                        std::time::Duration::from_secs(query_timeout_seconds),
                        sqlx::query(crate::db::dynamic_sql(&stmt))
                            .fetch(&mut *conn)
                            .take(row_limit.saturating_sub(total_rows) + 1)
                            .try_collect::<Vec<_>>(),
                    )
                    .await
                    .map_err(|_| None)?
                    .map_err(|e| Some(CoreError::from(e).context("Query failed")))?;
                    let res = process_rows!(rows);
                    account_query_result(
                        &res,
                        &mut total_rows,
                        &mut total_bytes,
                        row_limit,
                        result_byte_limit,
                    )
                    .map_err(Some)?;
                    results.push(res);
                }
                Ok(results)
            }
            .await;
            match outcome {
                Err(None) => {
                    if let Some(id) = connection_id {
                        cancel_statement(&PoolWrapper::Mysql(p.clone()), id as i64).await;
                    }
                    // Left mid-statement, so it is closed rather than returned to the pool.
                    drop(conn.detach());
                    Err(CoreError::timeout(format!(
                        "Query timed out after {query_timeout_seconds} seconds"
                    )))
                }
                other => other.map_err(|e| e.unwrap_or_else(|| CoreError::other("Query failed"))),
            }
        }
        PoolWrapper::Postgres(p) => {
            let stmts = split_sql_statements(&query, Engine::Postgres);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err(CoreError::invalid(
                    "A query batch cannot exceed 100 statements",
                ));
            }
            // One connection for the whole script, so a statement still running when the
            // timeout fires can be cancelled by backend id. Not behind a transaction pooler,
            // where the backend is shared and the id could belong to another client.
            let mut conn = p
                .acquire()
                .await
                .map_err(|e| CoreError::from(e).context("Query failed"))?;
            let backend: Option<i32> = if policy.transaction_pooler {
                None
            } else {
                sqlx::query_scalar("SELECT pg_backend_pid()")
                    .fetch_one(&mut *conn)
                    .await
                    .ok()
            };
            // A read-only session's `default_transaction_read_only` can be switched off from a
            // plain SELECT (`set_config`), so read-only scripts run in an explicit READ ONLY
            // transaction instead: it cannot become read-write once a query has run, and the
            // rollback undoes any setting a statement changed.
            if policy.read_only {
                sqlx::query("BEGIN TRANSACTION READ ONLY")
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| CoreError::from(e).context("Query failed"))?;
            }
            let outcome: Result<Vec<QueryResult>, Option<CoreError>> = async {
                let mut results = Vec::new();
                let (mut total_rows, mut total_bytes) = (0usize, 0usize);
                for stmt in stmts {
                    let rows = tokio::time::timeout(
                        std::time::Duration::from_secs(query_timeout_seconds),
                        sqlx::query(crate::db::dynamic_sql(&stmt))
                            .fetch(&mut *conn)
                            .take(row_limit.saturating_sub(total_rows) + 1)
                            .try_collect::<Vec<_>>(),
                    )
                    .await
                    .map_err(|_| None)?
                    .map_err(|e| Some(CoreError::from(e).context("Query failed")))?;
                    let res = process_rows!(rows);
                    account_query_result(
                        &res,
                        &mut total_rows,
                        &mut total_bytes,
                        row_limit,
                        result_byte_limit,
                    )
                    .map_err(Some)?;
                    results.push(res);
                }
                Ok(results)
            }
            .await;
            match outcome {
                Err(None) => {
                    if let Some(pid) = backend {
                        cancel_statement(&PoolWrapper::Postgres(p.clone()), pid as i64).await;
                    }
                    // Left mid-statement, so it is closed rather than returned to the pool.
                    drop(conn.detach());
                    Err(CoreError::timeout(format!(
                        "Query timed out after {query_timeout_seconds} seconds"
                    )))
                }
                other => {
                    if policy.read_only
                        && sqlx::query("ROLLBACK").execute(&mut *conn).await.is_err()
                    {
                        drop(conn.detach());
                    }
                    other.map_err(|e| e.unwrap_or_else(|| CoreError::other("Query failed")))
                }
            }
        }
        PoolWrapper::Sqlite(p) => {
            let stmts = split_sql_statements(&query, Engine::Sqlite);
            if stmts.len() > MAX_QUERY_STATEMENTS {
                return Err(CoreError::invalid(
                    "A query batch cannot exceed 100 statements",
                ));
            }
            let mut results = Vec::new();
            let mut total_rows = 0usize;
            let mut total_bytes = 0usize;

            for stmt in stmts {
                let rows = tokio::time::timeout(
                    std::time::Duration::from_secs(query_timeout_seconds),
                    sqlx::query(crate::db::dynamic_sql(&stmt))
                        .fetch(&p)
                        .take(row_limit.saturating_sub(total_rows) + 1)
                        .try_collect::<Vec<_>>(),
                )
                .await
                .map_err(|_| {
                    CoreError::timeout(format!(
                        "Query timed out after {query_timeout_seconds} seconds"
                    ))
                })?
                .map_err(|e| CoreError::from(e).context("Query failed"))?;
                let res = process_rows!(rows);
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
            let statements = split_sql_statements(&query, Engine::Mssql);
            if statements.len() > MAX_QUERY_STATEMENTS {
                return Err(CoreError::invalid(
                    "A query batch cannot exceed 100 statements",
                ));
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
                            .map_err(|e| {
                                CoreError::from(e).with_message("SQL Server query failed")
                            })?
                            .into_results()
                            .await
                            .map_err(|_| {
                                CoreError::other("Failed to read SQL Server query results")
                            })
                    },
                )
                .await
                .map_err(|_| {
                    CoreError::timeout(format!(
                        "Query timed out after {query_timeout_seconds} seconds"
                    ))
                })??;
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
            let statements = split_sql_statements(&query, Engine::Oracle);
            if statements.len() > MAX_QUERY_STATEMENTS {
                return Err(CoreError::invalid(
                    "A query batch cannot exceed 100 statements",
                ));
            }
            let read_only_statements: Vec<bool> = statements
                .iter()
                .map(|statement| is_read_only_query(statement, Engine::Oracle))
                .collect();
            let connection = connection.clone();
            let task = tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| CoreError::other("Oracle connection lock failed"))?;
                let mut results = Vec::new();
                for (statement, read_only) in statements.iter().zip(read_only_statements) {
                    if read_only {
                        results.push(oracle_select_result(&connection, statement)?);
                    } else {
                        connection.execute(statement, &[]).map_err(|e| {
                            CoreError::from(e).with_message("Oracle statement failed")
                        })?;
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
                    .map_err(|_| {
                        CoreError::timeout(format!(
                            "Query timed out after {query_timeout_seconds} seconds"
                        ))
                    })?
                    .map_err(|_| CoreError::other("Oracle query worker failed"))??;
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

pub async fn get_columns(
    state: &AppState,
    connection_string: String,
    table_name: String,
) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &connection_string).await?;

    match pool {
        PoolWrapper::Mysql(p) => {
            let query = format!(
                "SHOW COLUMNS FROM {}",
                escape_identifier(&table_name, Engine::Mysql)
            );
            let rows = sqlx::query(crate::db::dynamic_sql(&query))
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch columns"))?;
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
                .map_err(|_| CoreError::other("Failed to fetch SQL Server columns"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read SQL Server columns"))?;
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
                    .map_err(|_| CoreError::other("Oracle connection lock failed"))?;
                let rows = connection
                    .query_as::<String>(
                        "SELECT COLUMN_NAME FROM USER_TAB_COLUMNS WHERE TABLE_NAME = :1 ORDER BY COLUMN_ID",
                        &[&table_name.to_uppercase()],
                    )
                    .map_err(|_| CoreError::other("Failed to fetch Oracle columns"))?;
                rows.map(|row| {
                    row.map_err(|_| CoreError::other("Failed to read an Oracle column name"))
                })
                .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| CoreError::other("Oracle column discovery worker failed"))?
        }
        PoolWrapper::Postgres(p) => {
            let query = "SELECT column_name::TEXT FROM information_schema.columns WHERE table_name = $1 AND table_schema = 'public'";
            let rows = sqlx::query(crate::db::dynamic_sql(query))
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch columns"))?;
            let columns: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(0).unwrap_or_default())
                .collect();
            Ok(columns)
        }
        PoolWrapper::Sqlite(p) => {
            let query = format!(
                "PRAGMA table_info({})",
                escape_identifier(&table_name, Engine::Sqlite)
            );
            let rows = sqlx::query(crate::db::dynamic_sql(&query))
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch columns"))?;
            // PRAGMA table_info returns: cid, name, type, notnull, dflt_value, pk at indices
            // 0,1,2,3,4,5 name is index 1
            let columns: Vec<String> = rows
                .iter()
                .map(|row| row.try_get(1).unwrap_or_default())
                .collect();
            Ok(columns)
        }
    }
}

pub async fn get_tables(state: &AppState, connection_string: String) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &connection_string).await?;
    crate::catalog::list_tables(&pool, None).await
}

pub fn parse_sqlite_schema_row(row: &sqlx::sqlite::SqliteRow) -> ColumnSchema {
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

pub async fn get_table_schema(
    state: &AppState,
    connection_string: String,
    table_name: String,
) -> CoreResult<Vec<ColumnSchema>> {
    let pool = crate::db::get_connection(state, &connection_string).await?;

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

            let rows = sqlx::query(crate::db::dynamic_sql(query))
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(CoreError::from)?;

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

            let rows = sqlx::query(crate::db::dynamic_sql(query))
                .bind(&table_name)
                .fetch_all(&p)
                .await
                .map_err(CoreError::from)?;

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
                escape_identifier(&table_name, Engine::Sqlite)
            );
            let rows = sqlx::query(crate::db::dynamic_sql(&query))
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch schema"))?;

            let mut schema: Vec<ColumnSchema> = rows.iter().map(parse_sqlite_schema_row).collect();

            // SQLite FK
            let fk_query = format!(
                "PRAGMA foreign_key_list({})",
                escape_identifier(&table_name, Engine::Sqlite)
            );
            if let Ok(fk_rows) = sqlx::query(crate::db::dynamic_sql(&fk_query))
                .fetch_all(&p)
                .await
            {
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
                .map_err(|_| CoreError::other("Failed to fetch SQL Server table schema"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read SQL Server table schema"))?;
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
                    .map_err(|_| CoreError::other("Oracle connection lock failed"))?;
                let rows = connection
                    .query(
                        "SELECT c.COLUMN_NAME, c.DATA_TYPE, c.NULLABLE, c.DATA_DEFAULT, c.IDENTITY_COLUMN, CASE WHEN pk.COLUMN_NAME IS NULL THEN 'NO' ELSE 'YES' END FROM USER_TAB_COLUMNS c LEFT JOIN (SELECT cols.TABLE_NAME, cols.COLUMN_NAME FROM USER_CONSTRAINTS cons JOIN USER_CONS_COLUMNS cols ON cons.CONSTRAINT_NAME = cols.CONSTRAINT_NAME WHERE cons.CONSTRAINT_TYPE = 'P') pk ON pk.TABLE_NAME = c.TABLE_NAME AND pk.COLUMN_NAME = c.COLUMN_NAME WHERE c.TABLE_NAME = :1 ORDER BY c.COLUMN_ID",
                        &[&table_name.to_uppercase()],
                    )
                    .map_err(|_| CoreError::other("Failed to fetch Oracle table schema"))?;
                let mut schema = Vec::new();
                for row in rows {
                    let row = row.map_err(|_| CoreError::other("Failed to read an Oracle schema row"))?;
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
            .map_err(|_| CoreError::other("Oracle schema discovery worker failed"))?
        }
    }
}

pub async fn truncate_table(
    state: &AppState,
    connection_string: String,
    table_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let sql = ddl_sql::truncate_table(pool.engine(), &table_name)
        .ok_or("Table truncation is not available for this database engine yet")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to truncate table"))
}

pub async fn drop_table(
    state: &AppState,
    connection_string: String,
    table_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let sql = ddl_sql::drop_table(pool.engine(), &table_name)
        .ok_or("Dropping tables is not available for this database engine yet")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to drop table"))
}

pub async fn duplicate_table(
    state: &AppState,
    connection_string: String,
    source_table: String,
    new_table: String,
    include_data: bool,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let statements =
        ddl_sql::duplicate_table(pool.engine(), &source_table, &new_table, include_data)
            .ok_or("Duplicating tables is not available for this database engine yet")?;
    pool.execute_all(&statements)
        .await
        .map_err(|e| e.context("Failed to duplicate table"))
}

pub async fn get_databases(state: &AppState, connection_string: String) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &connection_string).await?;
    crate::catalog::list_databases(&pool).await
}

pub async fn create_database(
    state: &AppState,
    connection_string: String,
    database_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let sql = ddl_sql::create_database(pool.engine(), &database_name)
        .ok_or("Creating databases is not available for this database engine")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to create database"))
}

pub async fn duplicate_database(
    state: &AppState,
    connection_string: String,
    source_database: String,
    target_database: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    match pool.engine_name() {
        "mysql" => {
            let create = ddl_sql::create_database(Engine::Mysql, &target_database)
                .ok_or("Creating databases is not available for this database engine")?;
            pool.execute(&create, &[])
                .await
                .map_err(|e| e.context("Failed to create target database"))?;
            // Copy each table with its keys and indexes (MySQL has no database template).
            for table in crate::catalog::list_tables(&pool, Some(&source_database)).await? {
                let statements = ddl_sql::mysql_copy_table_between_databases(
                    &source_database,
                    &target_database,
                    &table,
                );
                pool.execute_all(&statements)
                    .await
                    .map_err(|e| e.context(format!("Failed to copy table {table}")))?;
            }
            Ok(())
        }
        "postgres" => {
            // The source must have no other active connections for TEMPLATE to succeed.
            let sql = format!(
                "CREATE DATABASE {} WITH TEMPLATE {}",
                escape_identifier(&target_database, Engine::Postgres),
                escape_identifier(&source_database, Engine::Postgres)
            );
            pool.execute(&sql, &[]).await.map(|_| ()).map_err(|e| {
                if e.message().contains("is being accessed by other users") {
                    e.with_message(format!(
                        "PostgreSQL can only copy a database that has no open connections, and \"{source_database}\" is in use (DB+ keeps connections to the database a workspace or this connection opens). Connect with a profile whose database is a different one, close other sessions on \"{source_database}\", and try again."
                    ))
                } else {
                    e
                }
            })
        }
        "sqlite" => Err(CoreError::other(
            "Duplicating a SQLite database means copying its file; use your file manager"
                .to_string(),
        )),
        _ => Err(CoreError::not_supported(
            "Duplicating databases is not available for this database engine yet",
        )),
    }
}

pub async fn create_table(
    state: &AppState,
    connection_string: String,
    table_name: String,
    columns: Vec<ColumnSchema>,
    foreign_keys: Vec<ForeignKeyInput>,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;

    let engine = pool.engine();

    let sql = generate_create_table_sql(&table_name, &columns, &foreign_keys, engine)?;

    match pool {
        PoolWrapper::Mysql(p) => {
            sqlx::query(crate::db::dynamic_sql(&sql))
                .execute(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to create table"))?;
        }
        PoolWrapper::Postgres(p) => {
            // Execute. Note: SERIAL implies sequence creation automatically.
            sqlx::query(crate::db::dynamic_sql(&sql))
                .execute(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to create table"))?;
        }
        PoolWrapper::Sqlite(p) => {
            sqlx::query(crate::db::dynamic_sql(&sql))
                .execute(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to create table"))?;
        }
        PoolWrapper::Mssql(_) | PoolWrapper::Oracle(_) => {
            return Err(CoreError::not_supported(
                "Creating tables is not available for this database engine yet",
            ))
        }
    }

    Ok(())
}

pub async fn delete_database(
    state: &AppState,
    connection_string: String,
    database_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &connection_string).await?;
    let sql = ddl_sql::drop_database(pool.engine(), &database_name)
        .ok_or("Deleting databases is not available for this database engine")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to delete database"))
}

pub async fn get_table_data(
    state: &AppState,
    connection_string: String,
    table_name: String,
    page: i32,
    page_size: i32,
    filters: FilterGroup,
    sort: Option<SortState>,
) -> CoreResult<TableDataResponse> {
    let policy = crate::db::get_session_policy(state, &connection_string)?;
    let maximum_page_size = policy.query_row_limit.min(100_000);
    validate_table_page_request(page, page_size, maximum_page_size)?;
    let result_byte_limit = policy.query_result_limit_bytes;
    let pool = crate::db::get_connection(state, &connection_string).await?;
    let offset = (page as i64 - 1) * page_size as i64;

    match pool {
        PoolWrapper::Mysql(p) => {
            let escaped_table = escape_identifier(&table_name, Engine::Mysql);
            let (where_clause, values) = build_where_clause(&filters, Engine::Mysql)?;
            let order_by = build_order_by(&sort, Engine::Mysql)?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(crate::db::dynamic_sql(&data_query));
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::mysql::MySqlRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Data fetch failed"))?;

            let mut result_data = process_rows!(data_rows);

            // If no rows, fetch column names from schema
            if result_data.columns.is_empty() {
                let cols_query = format!("DESCRIBE {}", escaped_table);
                let col_rows: Vec<sqlx::mysql::MySqlRow> =
                    sqlx::query(crate::db::dynamic_sql(&cols_query))
                        .fetch_all(&p)
                        .await
                        .unwrap_or_default();
                result_data.columns = col_rows
                    .iter()
                    .filter_map(|r| r.try_get::<String, _>(0).ok())
                    .collect();
            }
            enforce_table_result_budget(&result_data, maximum_page_size, result_byte_limit)?;

            let mut count_statement =
                sqlx::query_as::<_, (i64,)>(crate::db::dynamic_sql(&count_query));
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Count fetch failed"))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
        PoolWrapper::Postgres(p) => {
            let escaped_table = escape_identifier(&table_name, Engine::Postgres);
            let (where_clause, values) = build_where_clause(&filters, Engine::Postgres)?;
            let order_by = build_order_by(&sort, Engine::Postgres)?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(crate::db::dynamic_sql(&data_query));
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::postgres::PgRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Data fetch failed"))?;

            let mut result_data = process_rows!(data_rows);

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
            enforce_table_result_budget(&result_data, maximum_page_size, result_byte_limit)?;

            let mut count_statement =
                sqlx::query_as::<_, (i64,)>(crate::db::dynamic_sql(&count_query));
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Count fetch failed"))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
        PoolWrapper::Sqlite(p) => {
            let escaped_table = escape_identifier(&table_name, Engine::Sqlite);
            let (where_clause, values) = build_where_clause(&filters, Engine::Sqlite)?;
            let order_by = build_order_by(&sort, Engine::Sqlite)?;

            let data_query = format!(
                "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
                escaped_table, where_clause, order_by, page_size, offset
            );
            let count_query = format!("SELECT COUNT(*) FROM {} {}", escaped_table, where_clause);

            let mut data_statement = sqlx::query(crate::db::dynamic_sql(&data_query));
            for value in &values {
                data_statement = data_statement.bind(value);
            }
            let data_rows: Vec<sqlx::sqlite::SqliteRow> = data_statement
                .fetch_all(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Data fetch failed"))?;

            let mut result_data = process_rows!(data_rows);

            // If no rows, fetch column names from PRAGMA table_info
            if result_data.columns.is_empty() {
                let cols_query = format!("PRAGMA table_info({})", escaped_table);
                let col_rows: Vec<sqlx::sqlite::SqliteRow> =
                    sqlx::query(crate::db::dynamic_sql(&cols_query))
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
            enforce_table_result_budget(&result_data, maximum_page_size, result_byte_limit)?;

            let mut count_statement =
                sqlx::query_as::<_, (i64,)>(crate::db::dynamic_sql(&count_query));
            for value in &values {
                count_statement = count_statement.bind(value);
            }
            let count_row = count_statement
                .fetch_one(&p)
                .await
                .map_err(|e| CoreError::from(e).context("Count fetch failed"))?;

            Ok(TableDataResponse {
                data: result_data,
                total_count: count_row.0,
            })
        }
        PoolWrapper::Mssql(client) => {
            let (where_clause, values) = build_where_clause(&filters, Engine::Mssql)?;
            if !where_clause.is_empty() || !values.is_empty() {
                return Err(
                    CoreError::not_supported("Grid filters are not available for SQL Server in this release; use the SQL editor for filtered queries"
                        .to_string()),
                );
            }
            let escaped_table = escape_identifier(&table_name, Engine::Mssql);
            let order_by = build_order_by(&sort, Engine::Mssql)?;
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
                .map_err(|_| CoreError::other("Failed to fetch SQL Server table data"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read SQL Server table data"))?;
            let mut data = mssql_rows_to_result(data_rows);
            if data.columns.is_empty() {
                let column_rows = client
                    .query(
                        "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = @P1 ORDER BY ORDINAL_POSITION",
                        &[&table_name],
                    )
                    .await
                    .map_err(|_| CoreError::other("Failed to fetch SQL Server columns"))?
                    .into_first_result()
                    .await
                    .map_err(|_| CoreError::other("Failed to read SQL Server columns"))?;
                data.columns = column_rows
                    .iter()
                    .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                    .collect();
            }
            enforce_table_result_budget(&data, maximum_page_size, result_byte_limit)?;
            let count_rows = client
                .simple_query(count_query)
                .await
                .map_err(|_| CoreError::other("Failed to count SQL Server table rows"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read the SQL Server row count"))?;
            let total_count = count_rows
                .first()
                .and_then(|row| row.get::<i64, _>(0))
                .unwrap_or_default();
            Ok(TableDataResponse { data, total_count })
        }
        PoolWrapper::Oracle(connection) => {
            let (where_clause, values) = build_where_clause(&filters, Engine::Oracle)?;
            if !where_clause.is_empty() || !values.is_empty() {
                return Err(
                    CoreError::not_supported("Grid filters are not available for Oracle in this release; use the SQL editor for filtered queries"
                        .to_string()),
                );
            }
            let escaped_table = escape_identifier(&table_name, Engine::Oracle);
            let order_by = build_order_by(&sort, Engine::Oracle)?;
            let data_query = format!(
                "SELECT * FROM {escaped_table} {order_by} OFFSET {offset} ROWS FETCH NEXT {page_size} ROWS ONLY"
            );
            let count_query = format!("SELECT COUNT(*) FROM {escaped_table}");
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| CoreError::other("Oracle connection lock failed"))?;
                let mut data = oracle_select_result(&connection, &data_query)?;
                if data.columns.is_empty() {
                    let rows = connection
                        .query_as::<String>(
                            "SELECT COLUMN_NAME FROM USER_TAB_COLUMNS WHERE TABLE_NAME = :1 ORDER BY COLUMN_ID",
                            &[&table_name.to_uppercase()],
                        )
                        .map_err(|_| CoreError::other("Failed to fetch Oracle columns"))?;
                    data.columns = rows.filter_map(Result::ok).collect();
                }
                enforce_table_result_budget(&data, maximum_page_size, result_byte_limit)?;
                let total_count = connection
                    .query_row_as::<i64>(&count_query, &[])
                    .map_err(|_| CoreError::other("Failed to count Oracle table rows"))?;
                Ok(TableDataResponse { data, total_count })
            })
            .await
            .map_err(|_| CoreError::other("Oracle table data worker failed"))?
        }
    }
}

/// Decides whether the app may read or write a filesystem path; the app answers from the folder
/// the user picked.
pub type PathAuthorizer = dyn Fn(&std::path::Path) -> bool + Send + Sync;

pub async fn export_schema(
    state: &AppState,
    is_allowed: &PathAuthorizer,
    connection_string: String,
    directory_path: String,
) -> CoreResult<String> {
    use std::fs;
    use std::path::Path;

    let pool = crate::db::get_connection(state, &connection_string).await?;

    let engine = pool.engine();

    let tables = get_tables(state, connection_string.clone()).await?;

    let dir = Path::new(&directory_path).canonicalize().map_err(|_| {
        CoreError::not_found("The export directory does not exist or cannot be accessed")
    })?;
    if !dir.is_dir() {
        return Err(CoreError::invalid(
            "The export destination must be a directory",
        ));
    }
    if !is_allowed(&dir) {
        return Err(CoreError::invalid(
            "Select the export directory with the system folder picker first",
        ));
    }

    let mut log = String::new();
    let mut success_count = 0;

    // Read every schema first, so tables can be written in foreign-key order.
    let mut schemas: Vec<(String, Vec<ColumnSchema>)> = Vec::new();
    for table in tables {
        let schema = match get_table_schema(state, connection_string.clone(), table.clone()).await {
            Ok(cols) if engine == Engine::Mysql => mysql_full_types(&pool, &table, cols).await,
            other => other,
        };
        match schema {
            Ok(cols) => schemas.push((table, cols)),
            Err(e) => log.push_str(&format!("Failed to get schema for {}: {}\n", table, e)),
        }
    }
    let names: Vec<String> = schemas.iter().map(|(t, _)| t.clone()).collect();
    let references: Vec<Vec<String>> = schemas
        .iter()
        .map(|(_, cols)| {
            cols.iter()
                .filter_map(|c| c.foreign_key.as_ref().map(|fk| fk.referenced_table.clone()))
                .collect()
        })
        .collect();
    let (order, cut) = schema_export_order(&names, &references);

    for (index, position) in order.into_iter().enumerate() {
        let (table, cols) = &schemas[position];
        let actions = foreign_key_actions(&pool, table).await;
        let mut foreign_keys = Vec::new();
        for column in cols {
            let Some(fk) = &column.foreign_key else {
                continue;
            };
            if cut.contains(&(position, fk.referenced_table.clone())) {
                log.push_str(&format!(
                    "Left out the foreign key {}.{} -> {}: the tables reference each other\n",
                    table, column.name, fk.referenced_table
                ));
                continue;
            }
            let (on_delete, on_update) = actions
                .get(&column.name)
                .cloned()
                .unwrap_or_else(|| ("NO ACTION".into(), "NO ACTION".into()));
            foreign_keys.push(crate::services::schema_sql::ForeignKeyInput {
                column: column.name.clone(),
                ref_table: fk.referenced_table.clone(),
                ref_column: fk.referenced_column.clone(),
                on_delete,
                on_update,
            });
        }
        let sql = match generate_create_table_sql(table, cols, &foreign_keys, engine) {
            Ok(sql) => sql,
            Err(e) => {
                log.push_str(&format!("Failed to export {}: {}\n", table, e));
                continue;
            }
        };
        let file_path = dir.join(safe_export_filename(table, index));
        if !is_allowed(&file_path) {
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

    log.push_str(&format!(
        "Export completed. {} tables exported.",
        success_count
    ));
    Ok(log)
}

/// The order to write tables in so each one's referenced tables come first (the files are
/// numbered in this order and imported by name). `references[i]` lists the tables table `i`
/// points to. Where tables reference each other in a cycle, the first table still waiting is
/// written anyway, and its references to tables not yet written are returned as cut.
pub fn schema_export_order(
    names: &[String],
    references: &[Vec<String>],
) -> (Vec<usize>, std::collections::HashSet<(usize, String)>) {
    let mut placed: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut order = Vec::new();
    let mut cut = std::collections::HashSet::new();
    let mut waiting: Vec<usize> = (0..names.len()).collect();
    while !waiting.is_empty() {
        let ready = waiting.iter().position(|&i| {
            references[i]
                .iter()
                .all(|r| r == &names[i] || placed.contains(r.as_str()) || !names.contains(r))
        });
        let position = ready.unwrap_or(0);
        let table = waiting.remove(position);
        if ready.is_none() {
            for r in &references[table] {
                if r != &names[table] && !placed.contains(r.as_str()) && names.contains(r) {
                    cut.insert((table, r.clone()));
                }
            }
        }
        placed.insert(names[table].as_str());
        order.push(table);
    }
    (order, cut)
}

/// ON DELETE / ON UPDATE of each foreign-key column of `table` (MySQL and Postgres); empty
/// when they cannot be read, which exports them as NO ACTION.
async fn foreign_key_actions(
    pool: &PoolWrapper,
    table: &str,
) -> std::collections::HashMap<String, (String, String)> {
    let rows = match pool {
        PoolWrapper::Mysql(p) => sqlx::query_as::<_, (String, String, String)>(
            "SELECT CAST(k.COLUMN_NAME AS CHAR), CAST(r.DELETE_RULE AS CHAR), CAST(r.UPDATE_RULE AS CHAR)
             FROM information_schema.KEY_COLUMN_USAGE k
             JOIN information_schema.REFERENTIAL_CONSTRAINTS r
               ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.TABLE_NAME = k.TABLE_NAME
              AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME
             WHERE k.TABLE_SCHEMA = DATABASE() AND k.TABLE_NAME = ?",
        )
        .bind(table)
        .fetch_all(p)
        .await
        .unwrap_or_else(|e| {
            log::warn!("Could not read foreign-key actions of {table}: {e}");
            Vec::new()
        }),
        PoolWrapper::Postgres(p) => sqlx::query_as::<_, (String, String, String)>(
            // Constraint names are only unique per table, so read them for this table's oid.
            "SELECT att.attname::TEXT, CASE c.confdeltype WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' WHEN 'd' THEN 'SET DEFAULT' WHEN 'r' THEN 'RESTRICT' ELSE 'NO ACTION' END,
                    CASE c.confupdtype WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' WHEN 'd' THEN 'SET DEFAULT' WHEN 'r' THEN 'RESTRICT' ELSE 'NO ACTION' END
             FROM pg_constraint c
             JOIN pg_attribute att ON att.attrelid = c.conrelid AND att.attnum = ANY (c.conkey)
             WHERE c.contype = 'f' AND c.conrelid = to_regclass(format('public.%I', $1::TEXT))",
        )
        .bind(table)
        .fetch_all(p)
        .await
        .unwrap_or_else(|e| {
            log::warn!("Could not read foreign-key actions of {table}: {e}");
            Vec::new()
        }),
        _ => Vec::new(),
    };
    rows.into_iter()
        .map(|(column, delete, update)| (column, (delete, update)))
        .collect()
}

/// MySQL's `DATA_TYPE` drops lengths and enum values (`varchar`, `enum`); a schema export needs
/// the full `COLUMN_TYPE` (`varchar(100)`, `int(10) unsigned`), and MariaDB defaults in MySQL form.
async fn mysql_full_types(
    pool: &PoolWrapper,
    table: &str,
    mut columns: Vec<ColumnSchema>,
) -> CoreResult<Vec<ColumnSchema>> {
    let PoolWrapper::Mysql(p) = pool else {
        return Ok(columns);
    };
    let rows = sqlx::query(
        "SELECT COLUMN_NAME, CAST(COLUMN_TYPE AS CHAR) FROM information_schema.COLUMNS
         WHERE TABLE_NAME = ? AND TABLE_SCHEMA = DATABASE()",
    )
    .bind(table)
    .fetch_all(p)
    .await
    .map_err(CoreError::from)?;
    let full: std::collections::HashMap<String, String> = rows
        .iter()
        .filter_map(|row| Some((row.try_get(0).ok()?, row.try_get(1).ok()?)))
        .collect();
    for column in &mut columns {
        if let Some(type_name) = full.get(&column.name) {
            column.type_name = type_name.clone();
        }
        column.default_value = column
            .default_value
            .as_deref()
            .map(crate::services::schema_sql::normalize_mysql_default)
            // MariaDB reports "no default" on a nullable column as the text NULL.
            .filter(|d| !(d == "NULL" && !column.is_nullable));
    }
    Ok(columns)
}

pub async fn import_schema(
    state: &AppState,
    is_allowed: &PathAuthorizer,
    connection_string: String,
    directory_path: String,
) -> CoreResult<String> {
    use std::fs;
    use std::path::Path;

    let dir = Path::new(&directory_path).canonicalize().map_err(|_| {
        CoreError::not_found("The import directory does not exist or cannot be accessed")
    })?;
    if !dir.is_dir() {
        return Err(CoreError::invalid("The import source must be a directory"));
    }
    if !is_allowed(&dir) {
        return Err(CoreError::invalid(
            "Select the import directory with the system folder picker first",
        ));
    }

    let pool = crate::db::get_write_connection(state, &connection_string).await?;

    // By name: the export numbers its files so referenced tables come first.
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| CoreError::from(e).context("Failed to read directory"))?
        .take(MAX_SCHEMA_IMPORT_FILES + 1)
        .collect();
    entries.sort_by_key(|entry| entry.as_ref().map(|e| e.file_name()).ok());
    let mut log = String::new();
    let mut success_count = 0;
    let mut error_count = 0;

    for (entry_index, entry) in entries.into_iter().enumerate() {
        if entry_index >= MAX_SCHEMA_IMPORT_FILES {
            return Err(CoreError::invalid(format!(
                "Import is limited to {} schema files",
                MAX_SCHEMA_IMPORT_FILES
            )));
        }
        if let Ok(entry) = entry {
            let path = entry.path();
            let file_type = entry.file_type().map_err(CoreError::from)?;
            if file_type.is_file()
                && !file_type.is_symlink()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
            {
                if !is_allowed(&path) {
                    error_count += 1;
                    log.push_str(&format!(
                        "Skipped unapproved file {}\n",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    continue;
                }
                let metadata = entry.metadata().map_err(CoreError::from)?;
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
                                let stmts = split_sql_statements(&sql, Engine::Mysql);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) =
                                        sqlx::query(crate::db::dynamic_sql(&stmt)).execute(p).await
                                    {
                                        log.push_str(&format!("Error in {}: {}\n", filename, e));
                                        file_error = true;
                                        break;
                                    }
                                }
                            }
                            PoolWrapper::Postgres(ref p) => {
                                let stmts = split_sql_statements(&sql, Engine::Postgres);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) =
                                        sqlx::query(crate::db::dynamic_sql(&stmt)).execute(p).await
                                    {
                                        log.push_str(&format!("Error in {}: {}\n", filename, e));
                                        file_error = true;
                                        break;
                                    }
                                }
                            }
                            PoolWrapper::Sqlite(ref p) => {
                                let stmts = split_sql_statements(&sql, Engine::Sqlite);
                                for stmt in stmts {
                                    if stmt.trim().is_empty() {
                                        continue;
                                    }
                                    if let Err(e) =
                                        sqlx::query(crate::db::dynamic_sql(&stmt)).execute(p).await
                                    {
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

#[cfg(test)]
mod security_tests {
    use super::{
        account_query_result, build_order_by, build_where_clause, is_read_only_statement,
        normalize_referential_action, safe_export_filename, validate_table_page_request,
        validate_type_name, FilterCondition, FilterGroup, FilterNode, QueryResult, SortState,
    };
    use crate::features::engines::Engine;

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

        let (clause, values) = build_where_clause(&filters, Engine::Postgres).unwrap();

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
        assert!(build_where_clause(&filters, Engine::Sqlite).is_err());

        let sort = Some(SortState {
            column: "id".into(),
            direction: "DESC; DROP TABLE users".into(),
        });
        assert!(build_order_by(&sort, Engine::Sqlite).is_err());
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

    #[test]
    fn table_page_sizes_allow_large_bounded_pages() {
        assert!(validate_table_page_request(1, 200, 10_000).is_ok());
        assert!(validate_table_page_request(1, 5_000, 10_000).is_ok());
        assert!(validate_table_page_request(1, 10_000, 10_000).is_ok());
        assert!(validate_table_page_request(1, 10_001, 10_000).is_err());
        assert!(validate_table_page_request(0, 200, 10_000).is_err());
    }
}

#[cfg(test)]
mod export_order_tests {
    use super::schema_export_order;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn referenced_tables_are_written_first() {
        let tables = names(&["empty", "orders", "users"]);
        let refs = vec![vec![], names(&["users"]), vec![]];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 2, 1]);
        assert!(cut.is_empty());
    }

    #[test]
    fn self_references_and_missing_tables_do_not_block() {
        let tables = names(&["tree", "x"]);
        let refs = vec![names(&["tree"]), names(&["not_exported"])];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 1]);
        assert!(cut.is_empty());
    }

    #[test]
    fn a_cycle_is_broken_once_and_reported() {
        let tables = names(&["a", "b", "c"]);
        // a -> b -> a, and c -> a.
        let refs = vec![names(&["b"]), names(&["a"]), names(&["a"])];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 1, 2]);
        assert_eq!(cut.into_iter().collect::<Vec<_>>(), [(0, "b".to_string())]);
    }
}
