//! Single source for listing tables and databases. System objects are hidden and names are
//! sorted, so the sidebar and the `get_tables` / `get_databases` commands always agree.

use crate::db::PoolWrapper;
use crate::features::engines::Engine;
use crate::utils::escape_identifier;
use crate::{CoreError, CoreResult};
use sqlx::Row;

const MYSQL_SYSTEM_DATABASES: &[&str] =
    &["information_schema", "mysql", "performance_schema", "sys"];
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.retain(|name| !name.is_empty());
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Tables in the connection's current database, or in `database` where the engine can list
/// another database without reconnecting (MySQL).
pub async fn list_tables(pool: &PoolWrapper, database: Option<&str>) -> CoreResult<Vec<String>> {
    let names: Vec<String> = match pool {
        PoolWrapper::Mysql(p) => {
            let sql = match database.filter(|db| !db.is_empty()) {
                Some(db) => format!(
                    "SHOW FULL TABLES FROM {} WHERE Table_type = 'BASE TABLE'",
                    escape_identifier(db, Engine::Mysql)
                ),
                None => "SHOW FULL TABLES WHERE Table_type = 'BASE TABLE'".to_string(),
            };
            match sqlx::query(crate::db::dynamic_sql(&sql)).fetch_all(p).await {
                Ok(rows) => rows
                    .iter()
                    .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                    .collect(),
                // No database selected yet: nothing to list.
                Err(error) if error.to_string().contains("1046") => Vec::new(),
                Err(error) => return Err(CoreError::from(error).context("Failed to fetch tables")),
            }
        }
        PoolWrapper::Postgres(p) => {
            let rows = sqlx::query(
                "SELECT table_name::TEXT FROM information_schema.tables \
                 WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
            )
            .fetch_all(p)
            .await
            .map_err(|e| CoreError::from(e).context("Failed to fetch tables"))?;
            rows.iter()
                .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                .collect()
        }
        PoolWrapper::Sqlite(p) => {
            let rows = sqlx::query(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            )
            .fetch_all(p)
            .await
            .map_err(|e| CoreError::from(e).context("Failed to fetch tables"))?;
            rows.iter()
                .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                .collect()
        }
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .simple_query(
                    "SELECT TABLE_NAME FROM INFORMATION_SCHEMA.TABLES \
                     WHERE TABLE_TYPE = 'BASE TABLE' AND TABLE_SCHEMA NOT IN ('sys', 'INFORMATION_SCHEMA')",
                )
                .await
                .map_err(|_| CoreError::other("Failed to fetch SQL Server tables"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read SQL Server tables"))?;
            rows.iter()
                .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                .collect()
        }
        PoolWrapper::Oracle(connection) => {
            let connection = connection.clone();
            tokio::task::spawn_blocking(move || {
                let connection = connection
                    .lock()
                    .map_err(|_| CoreError::other("Oracle connection lock failed"))?;
                let rows = connection
                    .query_as::<String>(
                        "SELECT TABLE_NAME FROM USER_TABLES WHERE TABLE_NAME NOT LIKE 'BIN$%'",
                        &[],
                    )
                    .map_err(|_| CoreError::other("Failed to fetch Oracle tables"))?;
                rows.map(|row| {
                    row.map_err(|_| CoreError::other("Failed to read an Oracle table name"))
                })
                .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| CoreError::other("Oracle table discovery worker failed"))??
        }
    };
    Ok(sorted(names))
}

/// User databases visible on the server (system databases hidden). SQLite reports its file.
pub async fn list_databases(pool: &PoolWrapper) -> CoreResult<Vec<String>> {
    let names: Vec<String> = match pool {
        PoolWrapper::Mysql(p) => {
            let rows = sqlx::query("SHOW DATABASES")
                .fetch_all(p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch databases"))?;
            rows.iter()
                .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                .filter(|db| !MYSQL_SYSTEM_DATABASES.contains(&db.to_lowercase().as_str()))
                .collect()
        }
        PoolWrapper::Postgres(p) => {
            let rows = sqlx::query(
                "SELECT datname::TEXT FROM pg_database WHERE datistemplate = false AND datallowconn = true",
            )
            .fetch_all(p)
            .await
            .map_err(|e| CoreError::from(e).context("Failed to fetch databases"))?;
            rows.iter()
                .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                .collect()
        }
        PoolWrapper::Sqlite(p) => {
            let rows = sqlx::query("SELECT file FROM pragma_database_list WHERE name = 'main'")
                .fetch_all(p)
                .await
                .map_err(|e| CoreError::from(e).context("Failed to fetch databases"))?;
            rows.iter()
                .map(|row| row.try_get::<String, _>(0).unwrap_or_default())
                .collect()
        }
        PoolWrapper::Mssql(client) => {
            let mut client = client.lock().await;
            let rows = client
                .simple_query("SELECT name FROM sys.databases WHERE database_id > 4")
                .await
                .map_err(|_| CoreError::other("Failed to fetch SQL Server databases"))?
                .into_first_result()
                .await
                .map_err(|_| CoreError::other("Failed to read SQL Server databases"))?;
            rows.iter()
                .filter_map(|row| row.get::<&str, _>(0).map(str::to_string))
                .collect()
        }
        PoolWrapper::Oracle(_) => Vec::new(),
    };
    Ok(sorted(names))
}

#[cfg(test)]
mod tests {
    use super::sorted;

    #[test]
    fn sorts_case_insensitively_and_drops_empty_names() {
        let names = vec!["beta".into(), "".into(), "Alpha".into(), "gamma".into()];
        assert_eq!(sorted(names), vec!["Alpha", "beta", "gamma"]);
    }
}
