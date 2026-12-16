use super::*;

pub async fn get_columns(
    state: &AppState,
    session: SessionId,
    table_name: String,
) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &session).await?;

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

pub async fn get_tables(state: &AppState, session: SessionId) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &session).await?;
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
    session: SessionId,
    table_name: String,
) -> CoreResult<Vec<ColumnSchema>> {
    let pool = crate::db::get_connection(state, &session).await?;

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
