//! DDL for table and database management, per engine. Pure functions so the SQL can be unit
//! tested; `None` means the engine does not support the operation (yet).

use crate::utils::escape_identifier;

pub(crate) fn truncate_table(engine: &str, table: &str) -> Option<String> {
    let name = escape_identifier(table, engine);
    match engine {
        "mysql" | "postgres" => Some(format!("TRUNCATE TABLE {name}")),
        // SQLite has no TRUNCATE; an unqualified DELETE uses its truncate optimization.
        "sqlite" => Some(format!("DELETE FROM {name}")),
        _ => None,
    }
}

pub(crate) fn drop_table(engine: &str, table: &str) -> Option<String> {
    matches!(engine, "mysql" | "postgres" | "sqlite")
        .then(|| format!("DROP TABLE {}", escape_identifier(table, engine)))
}

/// Statements that copy `source` to `target`. MySQL and Postgres copy the structure first so
/// primary keys, indexes, defaults, and auto-increment columns survive (a plain
/// `CREATE TABLE … AS SELECT` drops them); data is then copied when requested.
pub(crate) fn duplicate_table(
    engine: &str,
    source: &str,
    target: &str,
    include_data: bool,
) -> Option<Vec<String>> {
    let (source, target) = (
        escape_identifier(source, engine),
        escape_identifier(target, engine),
    );
    let mut statements = match engine {
        "mysql" => vec![format!("CREATE TABLE {target} LIKE {source}")],
        "postgres" => vec![format!(
            "CREATE TABLE {target} (LIKE {source} INCLUDING ALL)"
        )],
        // SQLite cannot clone a definition; CREATE … AS SELECT keeps columns and (optionally) rows.
        "sqlite" => {
            let filter = if include_data { "" } else { " WHERE 1 = 0" };
            return Some(vec![format!(
                "CREATE TABLE {target} AS SELECT * FROM {source}{filter}"
            )]);
        }
        _ => return None,
    };
    if include_data {
        statements.push(format!("INSERT INTO {target} SELECT * FROM {source}"));
    }
    Some(statements)
}

/// Copies one MySQL table, with its keys and data, into another database.
pub(crate) fn mysql_copy_table_between_databases(
    source_db: &str,
    target_db: &str,
    table: &str,
) -> Vec<String> {
    let source = format!(
        "{}.{}",
        escape_identifier(source_db, "mysql"),
        escape_identifier(table, "mysql")
    );
    let target = format!(
        "{}.{}",
        escape_identifier(target_db, "mysql"),
        escape_identifier(table, "mysql")
    );
    vec![
        format!("CREATE TABLE {target} LIKE {source}"),
        format!("INSERT INTO {target} SELECT * FROM {source}"),
    ]
}

pub(crate) fn create_database(engine: &str, name: &str) -> Option<String> {
    matches!(engine, "mysql" | "postgres")
        .then(|| format!("CREATE DATABASE {}", escape_identifier(name, engine)))
}

pub(crate) fn drop_database(engine: &str, name: &str) -> Option<String> {
    matches!(engine, "mysql" | "postgres")
        .then(|| format!("DROP DATABASE {}", escape_identifier(name, engine)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_and_drop_per_engine() {
        assert_eq!(
            truncate_table("postgres", "users").unwrap(),
            r#"TRUNCATE TABLE "users""#
        );
        assert_eq!(
            truncate_table("sqlite", "users").unwrap(),
            r#"DELETE FROM "users""#
        );
        assert_eq!(drop_table("mysql", "users").unwrap(), "DROP TABLE `users`");
        assert!(truncate_table("mssql", "users").is_none());
        assert!(drop_table("oracle", "users").is_none());
    }

    #[test]
    fn duplicate_keeps_structure_on_mysql_and_postgres() {
        assert_eq!(
            duplicate_table("mysql", "users", "users_copy", true).unwrap(),
            vec![
                "CREATE TABLE `users_copy` LIKE `users`",
                "INSERT INTO `users_copy` SELECT * FROM `users`",
            ]
        );
        assert_eq!(
            duplicate_table("postgres", "users", "users_copy", false).unwrap(),
            vec![r#"CREATE TABLE "users_copy" (LIKE "users" INCLUDING ALL)"#]
        );
        assert_eq!(
            duplicate_table("sqlite", "users", "users_copy", false).unwrap(),
            vec![r#"CREATE TABLE "users_copy" AS SELECT * FROM "users" WHERE 1 = 0"#]
        );
        assert!(duplicate_table("mssql", "a", "b", true).is_none());
    }

    #[test]
    fn identifiers_are_escaped() {
        assert_eq!(
            drop_table("mysql", "x` ; DROP DATABASE y; --").unwrap(),
            "DROP TABLE `x`` ; DROP DATABASE y; --`"
        );
        assert_eq!(
            mysql_copy_table_between_databases("src", "dst", "t")[0],
            "CREATE TABLE `dst`.`t` LIKE `src`.`t`"
        );
        assert_eq!(
            create_database("postgres", "app").unwrap(),
            r#"CREATE DATABASE "app""#
        );
        assert!(create_database("sqlite", "app").is_none());
    }

    #[tokio::test]
    async fn sqlite_duplicate_runs_and_failures_roll_back() {
        use crate::db::PoolWrapper;
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let pool = PoolWrapper::Sqlite(pool);
        pool.execute("CREATE TABLE users (id INTEGER, name TEXT)", &[])
            .await
            .unwrap();
        pool.execute(
            "INSERT INTO users VALUES (?, ?)",
            &[Some("1".into()), Some("Ada".into())],
        )
        .await
        .unwrap();

        pool.execute_all(&duplicate_table("sqlite", "users", "users_copy", true).unwrap())
            .await
            .unwrap();
        assert_eq!(
            pool.execute("DELETE FROM users_copy", &[]).await.unwrap(),
            1
        );

        // The second statement fails, so the first must be rolled back with it.
        let failed = pool
            .execute_all(&[
                "CREATE TABLE half_done (id INTEGER)".into(),
                "NOT VALID SQL".into(),
            ])
            .await;
        assert!(failed.is_err());
        assert!(pool.execute("SELECT * FROM half_done", &[]).await.is_err());
    }
}
