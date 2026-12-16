use super::*;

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

pub async fn truncate_table(
    state: &AppState,
    session: SessionId,
    table_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
    let sql = ddl_sql::truncate_table(pool.engine(), &table_name)
        .ok_or("Table truncation is not available for this database engine yet")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to truncate table"))
}

pub async fn drop_table(
    state: &AppState,
    session: SessionId,
    table_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
    let sql = ddl_sql::drop_table(pool.engine(), &table_name)
        .ok_or("Dropping tables is not available for this database engine yet")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to drop table"))
}

pub async fn duplicate_table(
    state: &AppState,
    session: SessionId,
    source_table: String,
    new_table: String,
    include_data: bool,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
    let statements =
        ddl_sql::duplicate_table(pool.engine(), &source_table, &new_table, include_data)
            .ok_or("Duplicating tables is not available for this database engine yet")?;
    pool.execute_all(&statements)
        .await
        .map_err(|e| e.context("Failed to duplicate table"))
}

pub async fn create_table(
    state: &AppState,
    session: SessionId,
    table_name: String,
    columns: Vec<ColumnSchema>,
    foreign_keys: Vec<ForeignKeyInput>,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;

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

pub async fn get_table_data(
    state: &AppState,
    session: SessionId,
    table_name: String,
    page: i32,
    page_size: i32,
    filters: FilterGroup,
    sort: Option<SortState>,
) -> CoreResult<TableDataResponse> {
    let policy = crate::db::get_session_policy(state, &session)?;
    let maximum_page_size = policy.query_row_limit.min(100_000);
    validate_table_page_request(page, page_size, maximum_page_size)?;
    let result_byte_limit = policy.query_result_limit_bytes;
    let pool = crate::db::get_connection(state, &session).await?;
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
