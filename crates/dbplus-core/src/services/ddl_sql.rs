//! DDL for table and database management, per engine. Pure functions so the SQL can be unit
//! tested; `None` means the engine does not support the operation (yet).

use crate::features::engines::Engine;
use crate::models::ColumnSchema;
use crate::services::schema_sql::{format_default_value, validate_type_name};
use crate::utils::escape_identifier;
use crate::CoreError;
use crate::CoreResult;

fn supports_alter_column(engine: Engine) -> CoreResult<()> {
    if matches!(engine, Engine::Mysql | Engine::Postgres | Engine::Sqlite) {
        Ok(())
    } else {
        Err(CoreError::other(format!(
            "Altering columns is not supported for {engine}"
        )))
    }
}

/// `ALTER TABLE … DROP COLUMN …`.
pub fn drop_column(engine: Engine, table: &str, column: &str) -> CoreResult<String> {
    supports_alter_column(engine)?;
    if table.trim().is_empty() || column.trim().is_empty() {
        return Err(CoreError::invalid("Table and column names cannot be empty"));
    }
    Ok(format!(
        "ALTER TABLE {} DROP COLUMN {}",
        escape_identifier(table, engine),
        escape_identifier(column, engine)
    ))
}

/// `ALTER TABLE … ADD COLUMN …`. `column.type_name` already carries any length, e.g. `VARCHAR(255)`.
/// Primary-key and auto-increment markers are never added: those cannot be added to an existing
/// table this way, and a primary-key column is also never given NOT NULL or UNIQUE here.
pub fn add_column(engine: Engine, table: &str, column: &ColumnSchema) -> CoreResult<String> {
    supports_alter_column(engine)?;
    if table.trim().is_empty() || column.name.trim().is_empty() {
        return Err(CoreError::invalid("Table and column names cannot be empty"));
    }
    validate_type_name(&column.type_name)?;
    let mut definition = format!(
        "{} {}",
        escape_identifier(&column.name, engine),
        column.type_name
    );
    if !column.is_nullable && !column.is_primary_key {
        definition.push_str(" NOT NULL");
    }
    if column.is_unique && !column.is_primary_key {
        definition.push_str(" UNIQUE");
    }
    if let Some(default) = column.default_value.as_deref() {
        if !default.is_empty() && default != "AUTO_INCREMENT" {
            definition.push_str(&format!(" DEFAULT {}", format_default_value(default)));
        }
    }
    Ok(format!(
        "ALTER TABLE {} ADD COLUMN {definition}",
        escape_identifier(table, engine)
    ))
}

pub fn truncate_table(engine: Engine, table: &str) -> Option<String> {
    let name = escape_identifier(table, engine);
    match engine {
        Engine::Mysql | Engine::Postgres => Some(format!("TRUNCATE TABLE {name}")),
        // SQLite has no TRUNCATE; an unqualified DELETE uses its truncate optimization.
        Engine::Sqlite => Some(format!("DELETE FROM {name}")),
        _ => None,
    }
}

pub fn drop_table(engine: Engine, table: &str) -> Option<String> {
    matches!(engine, Engine::Mysql | Engine::Postgres | Engine::Sqlite)
        .then(|| format!("DROP TABLE {}", escape_identifier(table, engine)))
}

/// Statements that copy `source` to `target`. MySQL and Postgres copy the structure first so
/// primary keys, indexes, defaults, and auto-increment columns survive (a plain
/// `CREATE TABLE … AS SELECT` drops them); data is then copied when requested.
pub fn duplicate_table(
    engine: Engine,
    source: &str,
    target: &str,
    include_data: bool,
) -> Option<Vec<String>> {
    let (source, target) = (
        escape_identifier(source, engine),
        escape_identifier(target, engine),
    );
    let mut statements = match engine {
        Engine::Mysql => vec![format!("CREATE TABLE {target} LIKE {source}")],
        Engine::Postgres => vec![format!(
            "CREATE TABLE {target} (LIKE {source} INCLUDING ALL)"
        )],
        // SQLite cannot clone a definition; CREATE … AS SELECT keeps columns and (optionally) rows.
        Engine::Sqlite => {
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
pub fn mysql_copy_table_between_databases(
    source_db: &str,
    target_db: &str,
    table: &str,
) -> Vec<String> {
    let source = format!(
        "{}.{}",
        escape_identifier(source_db, Engine::Mysql),
        escape_identifier(table, Engine::Mysql)
    );
    let target = format!(
        "{}.{}",
        escape_identifier(target_db, Engine::Mysql),
        escape_identifier(table, Engine::Mysql)
    );
    vec![
        format!("CREATE TABLE {target} LIKE {source}"),
        format!("INSERT INTO {target} SELECT * FROM {source}"),
    ]
}

pub fn create_database(engine: Engine, name: &str) -> Option<String> {
    matches!(engine, Engine::Mysql | Engine::Postgres)
        .then(|| format!("CREATE DATABASE {}", escape_identifier(name, engine)))
}

pub fn drop_database(engine: Engine, name: &str) -> Option<String> {
    matches!(engine, Engine::Mysql | Engine::Postgres)
        .then(|| format!("DROP DATABASE {}", escape_identifier(name, engine)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::engines::Engine;

    #[test]
    fn truncate_and_drop_per_engine() {
        assert_eq!(
            truncate_table(Engine::Postgres, "users").unwrap(),
            r#"TRUNCATE TABLE "users""#
        );
        assert_eq!(
            truncate_table(Engine::Sqlite, "users").unwrap(),
            r#"DELETE FROM "users""#
        );
        assert_eq!(
            drop_table(Engine::Mysql, "users").unwrap(),
            "DROP TABLE `users`"
        );
        assert!(truncate_table(Engine::Mssql, "users").is_none());
        assert!(drop_table(Engine::Oracle, "users").is_none());
    }

    #[test]
    fn duplicate_keeps_structure_on_mysql_and_postgres() {
        assert_eq!(
            duplicate_table(Engine::Mysql, "users", "users_copy", true).unwrap(),
            vec![
                "CREATE TABLE `users_copy` LIKE `users`",
                "INSERT INTO `users_copy` SELECT * FROM `users`",
            ]
        );
        assert_eq!(
            duplicate_table(Engine::Postgres, "users", "users_copy", false).unwrap(),
            vec![r#"CREATE TABLE "users_copy" (LIKE "users" INCLUDING ALL)"#]
        );
        assert_eq!(
            duplicate_table(Engine::Sqlite, "users", "users_copy", false).unwrap(),
            vec![r#"CREATE TABLE "users_copy" AS SELECT * FROM "users" WHERE 1 = 0"#]
        );
        assert!(duplicate_table(Engine::Mssql, "a", "b", true).is_none());
    }

    #[test]
    fn identifiers_are_escaped() {
        assert_eq!(
            drop_table(Engine::Mysql, "x` ; DROP DATABASE y; --").unwrap(),
            "DROP TABLE `x`` ; DROP DATABASE y; --`"
        );
        assert_eq!(
            mysql_copy_table_between_databases("src", "dst", "t")[0],
            "CREATE TABLE `dst`.`t` LIKE `src`.`t`"
        );
        assert_eq!(
            create_database(Engine::Postgres, "app").unwrap(),
            r#"CREATE DATABASE "app""#
        );
        assert!(create_database(Engine::Sqlite, "app").is_none());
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

        pool.execute_all(&duplicate_table(Engine::Sqlite, "users", "users_copy", true).unwrap())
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

#[cfg(test)]
mod alter_tests {
    use super::{add_column, drop_column};
    use crate::features::engines::Engine;
    use crate::models::ColumnSchema;

    fn column(name: &str, type_name: &str) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            type_name: type_name.into(),
            is_nullable: true,
            is_primary_key: false,
            is_auto_increment: false,
            is_unique: false,
            default_value: None,
            foreign_key: None,
        }
    }

    #[test]
    fn drop_column_quotes_per_engine_and_escapes() {
        assert_eq!(
            drop_column(Engine::Mysql, "users", "email").unwrap(),
            "ALTER TABLE `users` DROP COLUMN `email`"
        );
        assert_eq!(
            drop_column(Engine::Postgres, "users", "e\"x").unwrap(),
            "ALTER TABLE \"users\" DROP COLUMN \"e\"\"x\""
        );
        assert!(drop_column(Engine::Mssql, "users", "email").is_err());
        assert!(drop_column(Engine::Mysql, "", "email").is_err());
    }

    #[test]
    fn add_column_matches_the_old_frontend_output() {
        let mut c = column("age", "INTEGER");
        c.is_nullable = false;
        c.is_unique = true;
        c.default_value = Some("0".into());
        assert_eq!(
            add_column(Engine::Sqlite, "users", &c).unwrap(),
            "ALTER TABLE \"users\" ADD COLUMN \"age\" INTEGER NOT NULL UNIQUE DEFAULT 0"
        );
    }

    #[test]
    fn add_column_never_carries_primary_key_or_auto_increment() {
        let mut c = column("id", "INTEGER");
        c.is_primary_key = true;
        c.is_nullable = false;
        c.is_unique = true;
        c.is_auto_increment = true;
        c.default_value = Some("AUTO_INCREMENT".into());
        assert_eq!(
            add_column(Engine::Mysql, "t", &c).unwrap(),
            "ALTER TABLE `t` ADD COLUMN `id` INTEGER"
        );
    }

    #[test]
    fn add_column_rejects_injection_in_type_and_quotes_defaults() {
        assert!(add_column(Engine::Postgres, "t", &column("a", "INT; DROP TABLE t")).is_err());
        let mut c = column("note", "TEXT");
        c.default_value = Some("it's".into());
        assert_eq!(
            add_column(Engine::Postgres, "t", &c).unwrap(),
            "ALTER TABLE \"t\" ADD COLUMN \"note\" TEXT DEFAULT 'it''s'"
        );
    }
}
