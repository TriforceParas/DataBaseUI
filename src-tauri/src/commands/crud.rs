use crate::db::PoolWrapper;
use crate::utils::escape_identifier;
use crate::AppState;
use serde::{Deserialize, Serialize};
use sqlx::Row;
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
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;

    let db_type = match pool {
        PoolWrapper::Sqlite(_) => "sqlite",
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
    };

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
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = match pool {
        PoolWrapper::Sqlite(_) => "sqlite",
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
    };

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
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = match pool {
        PoolWrapper::Sqlite(_) => "sqlite",
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
    };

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
    };

    Ok(rows_affected)
}

#[command]
pub async fn apply_batch_changes(
    state: State<'_, AppState>,
    connection_string: String,
    changes: Vec<BatchChange>,
) -> Result<u64, String> {
    if changes.is_empty() || changes.len() > 1_000 {
        return Err("A batch must contain between 1 and 1000 changes".to_string());
    }
    let pool = crate::db::get_connection(&state, &connection_string)
        .await
        .map_err(|e| e.to_string())?;
    let db_type = match pool {
        PoolWrapper::Sqlite(_) => "sqlite",
        PoolWrapper::Mysql(_) => "mysql",
        PoolWrapper::Postgres(_) => "postgres",
    };

    // Transactional Execution
    match pool {
        PoolWrapper::Sqlite(p) => {
            let mut tx = p.begin().await.map_err(|e| e.to_string())?;
            let mut total_affected = 0;

            for change in changes {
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

            tx.commit().await.map_err(|e: sqlx::Error| e.to_string())?;
            Ok(total_affected)
        }
        PoolWrapper::Mysql(p) => {
            let mut tx = p.begin().await.map_err(|e| e.to_string())?;
            let mut total_affected = 0;

            for change in changes {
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

            tx.commit().await.map_err(|e: sqlx::Error| e.to_string())?;
            Ok(total_affected)
        }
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
