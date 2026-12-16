use super::*;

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

pub async fn execute_query(
    state: &AppState,
    session: SessionId,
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
    let policy = crate::db::get_session_policy(state, &session)?;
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
    let pool = crate::db::get_connection(state, &session).await?;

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
