use super::*;

pub async fn get_databases(state: &AppState, session: SessionId) -> CoreResult<Vec<String>> {
    let pool = crate::db::get_connection(state, &session).await?;
    crate::catalog::list_databases(&pool).await
}

pub async fn create_database(
    state: &AppState,
    session: SessionId,
    database_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
    let sql = ddl_sql::create_database(pool.engine(), &database_name)
        .ok_or("Creating databases is not available for this database engine")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to create database"))
}

pub async fn duplicate_database(
    state: &AppState,
    session: SessionId,
    source_database: String,
    target_database: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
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

pub async fn delete_database(
    state: &AppState,
    session: SessionId,
    database_name: String,
) -> CoreResult<()> {
    let pool = crate::db::get_write_connection(state, &session).await?;
    let sql = ddl_sql::drop_database(pool.engine(), &database_name)
        .ok_or("Deleting databases is not available for this database engine")?;
    pool.execute(&sql, &[])
        .await
        .map(|_| ())
        .map_err(|e| e.context("Failed to delete database"))
}
