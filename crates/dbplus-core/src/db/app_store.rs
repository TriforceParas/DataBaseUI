//! The app's own SQLite store (`app_data.db`): creation, permissions, and inline migrations.

use crate::{CoreError, CoreResult};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Pool, Sqlite};
use std::fs;

pub async fn init_db(app_data_dir: &std::path::Path) -> CoreResult<Pool<Sqlite>> {
    if !app_data_dir.exists() {
        fs::create_dir_all(app_data_dir).map_err(CoreError::from)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(app_data_dir, fs::Permissions::from_mode(0o700)).map_err(|e| {
            CoreError::from(e).context("Failed to secure application data directory")
        })?;
    }

    let db_path = app_data_dir.join("app_data.db");

    // An empty file is a valid empty database; creating it here (owner-only on Unix) means it is
    // never readable by others, not even before the first connection.
    if !db_path.exists() {
        let mut create = fs::OpenOptions::new();
        create.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            create.mode(0o600);
        }
        create
            .open(&db_path)
            .map_err(|e| CoreError::from(e).context("Failed to create database"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&db_path, fs::Permissions::from_mode(0o600))
            .map_err(|e| CoreError::from(e).context("Failed to secure application database"))?;
    }

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .after_connect(|connection, _metadata| {
            Box::pin(async move {
                sqlx::query("PRAGMA foreign_keys = ON")
                    .execute(&mut *connection)
                    .await?;
                sqlx::query("PRAGMA secure_delete = ON")
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with(SqliteConnectOptions::new().filename(&db_path))
        .await
        .map_err(|e| CoreError::from(e).context("Failed to connect to database"))?;

    // Create credentials table first (since connections references it)
    create_table_schema(
        &pool,
        "credentials",
        "CREATE TABLE IF NOT EXISTS credentials (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            username TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    create_table_schema(
        &pool,
        "ssh_keys",
        "CREATE TABLE IF NOT EXISTS ssh_keys (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            public_key_fingerprint TEXT,
            is_encrypted INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    add_column_if_missing(
        &pool,
        "ALTER TABLE ssh_keys ADD COLUMN is_encrypted INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    create_table_schema(
        &pool,
        "tls_certificates",
        "CREATE TABLE IF NOT EXISTS tls_certificates (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            has_ca_certificate INTEGER NOT NULL DEFAULT 0,
            has_client_certificate INTEGER NOT NULL DEFAULT 0,
            has_client_key INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )
    .await?;

    // Check if connections table has old schema (session column)
    let connections_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='connections'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or(None)
    .unwrap_or_default();

    let needs_migration = connections_sql.contains("session");
    if needs_migration {
        migrate_legacy_connections(&pool).await?;
    }

    create_table_schema(&pool, "connections", CONNECTIONS_SCHEMA).await?;

    // Add SSH metadata to existing installations without rebuilding connections.
    for migration in [
        "ALTER TABLE connections ADD COLUMN ssh_enabled INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE connections ADD COLUMN ssh_host TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_port INTEGER DEFAULT 22",
        "ALTER TABLE connections ADD COLUMN ssh_username TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_key_id TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_host_key_policy TEXT DEFAULT 'strict'",
        "ALTER TABLE connections ADD COLUMN tls_certificate_id TEXT",
        "ALTER TABLE connections ADD COLUMN ssh_auth_method TEXT NOT NULL DEFAULT 'key'",
        "ALTER TABLE connections ADD COLUMN environment TEXT NOT NULL DEFAULT 'development'",
        "ALTER TABLE connections ADD COLUMN read_only INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE connections ADD COLUMN connect_timeout_seconds INTEGER NOT NULL DEFAULT 15",
        "ALTER TABLE connections ADD COLUMN query_timeout_seconds INTEGER NOT NULL DEFAULT 120",
        "ALTER TABLE connections ADD COLUMN query_row_limit INTEGER NOT NULL DEFAULT 10000",
        "ALTER TABLE connections ADD COLUMN query_result_limit_bytes INTEGER NOT NULL DEFAULT 10485760",
        "ALTER TABLE connections ADD COLUMN idle_timeout_seconds INTEGER NOT NULL DEFAULT 600",
        "ALTER TABLE connections ADD COLUMN ssh_timeout_seconds INTEGER NOT NULL DEFAULT 10",
        "ALTER TABLE connections ADD COLUMN cloud_provider TEXT",
        "ALTER TABLE connections ADD COLUMN last_opened_at DATETIME",
    ] {
        add_column_if_missing(&pool, migration).await?;
    }

    // Cleanup any stale migration tables from previous runs
    let _ = sqlx::query("DROP TABLE IF EXISTS tags_old")
        .execute(&pool)
        .await;
    let _ = sqlx::query("DROP TABLE IF EXISTS table_tags_old")
        .execute(&pool)
        .await;

    create_table_schema(
        &pool,
        "tags",
        "CREATE TABLE IF NOT EXISTS tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            connection_id INTEGER,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Migration: Check if tags table has the connection_id column
    // We check the actual SQL definition of the table
    let tags_table_sql: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type='table' AND name='tags'")
            .fetch_one(&pool)
            .await
            .unwrap_or_default();

    // Check if connection_id column exists OR if it points to the stale connections_old table
    if !tags_table_sql.contains("connection_id") || tags_table_sql.contains("connections_old") {
        log::info!("Migrating tags schema...");

        // 1. Rename existing table
        let _ = sqlx::query("DROP TABLE IF EXISTS tags_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE tags RENAME TO tags_old")
            .execute(&pool)
            .await;

        // 2. Create new table with correct schema
        create_table_schema(
            &pool,
            "tags",
            "CREATE TABLE IF NOT EXISTS tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                color TEXT NOT NULL,
                connection_id INTEGER,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        // 3. Copy data
        // Old table only had name and color, and likely created_at.
        // We copy what we can. Newly added columns connection_id and database_name will be NULL.
        let _ = sqlx::query(
            "INSERT INTO tags (id, name, color, created_at)
             SELECT id, name, color, created_at FROM tags_old",
        )
        .execute(&pool)
        .await;

        // 4. Drop old table
        let _ = sqlx::query("DROP TABLE tags_old").execute(&pool).await;
        log::info!("Migration of tags completed.");
    }

    create_table_schema(
        &pool,
        "table_tags",
        "CREATE TABLE IF NOT EXISTS table_tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            table_name TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT NOT NULL,
            tag_id INTEGER NOT NULL,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
            FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE,
            UNIQUE(table_name, connection_id, database_name, tag_id)
        );",
    )
    .await?;

    // Migration: Check if table_tags has the correct UNIQUE constraint
    // We check the actual SQL definition of the table
    let table_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='table_tags'",
    )
    .fetch_one(&pool)
    .await
    .unwrap_or_default();

    // The target unique constraint string we expect
    let expected_unique = "UNIQUE(table_name, connection_id, database_name, tag_id)";

    // Also check if database_name column exists (for the data copy part)
    // If table exists but doesn't have our unique constraint OR doesn't have the column (though unsafe to rely just on column if constraint is wrong)
    // Simplest robust check: if SQL doesn't contain our expected unique string, Re-create.

    // Normalizing string for check (simple contains)
    if !table_sql
        .replace(" ", "")
        .contains(&expected_unique.replace(" ", ""))
        || table_sql.contains("tags_old")
        || table_sql.contains("connections_old")
    {
        log::info!("Migrating table_tags schema...");

        // 1. Rename existing table
        let _ = sqlx::query("DROP TABLE IF EXISTS table_tags_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE table_tags RENAME TO table_tags_old")
            .execute(&pool)
            .await;

        // 2. Create new table with correct schema
        create_table_schema(
            &pool,
            "table_tags",
            "CREATE TABLE IF NOT EXISTS table_tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                table_name TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT NOT NULL,
                tag_id INTEGER NOT NULL,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
                FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE,
                UNIQUE(table_name, connection_id, database_name, tag_id)
            );",
        )
        .await?;

        // 3. Copy data
        // Check if old table has database_name column to decide how to copy
        let has_db_col_old: i32 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pragma_table_info('table_tags_old') WHERE name='database_name'",
        )
        .fetch_one(&pool)
        .await
        .unwrap_or(0);

        if has_db_col_old > 0 {
            // Old table has column, copy it directly
            let _ = sqlx::query(
                "INSERT INTO table_tags (id, table_name, connection_id, tag_id, database_name)
                 SELECT id, table_name, connection_id, tag_id, database_name FROM table_tags_old",
            )
            .execute(&pool)
            .await;
        } else {
            // Old table does NOT have column, default to empty string
            let _ = sqlx::query(
                "INSERT INTO table_tags (id, table_name, connection_id, tag_id, database_name)
                 SELECT id, table_name, connection_id, tag_id, '' FROM table_tags_old",
            )
            .execute(&pool)
            .await;
        }

        // 4. Drop old table
        let _ = sqlx::query("DROP TABLE table_tags_old")
            .execute(&pool)
            .await;
        log::info!("Migration of table_tags completed.");
    }

    // Migration: Check if saved_queries has database_name column
    let sq_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='saved_queries'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or_default()
    .unwrap_or_default();

    if !sq_sql.contains("database_name") {
        log::info!("Migrating saved_queries schema (adding database_name)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_queries_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_queries RENAME TO saved_queries_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_queries",
            "CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                query TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_queries (id, name, query, connection_id, created_at)
             SELECT id, name, query, connection_id, created_at FROM saved_queries_old",
        )
        .execute(&pool)
        .await;

        let _ = sqlx::query("DROP TABLE saved_queries_old")
            .execute(&pool)
            .await;
    } else if sq_sql.contains("connections_old") {
        log::info!("Migrating saved_queries schema (fixing stale foreign key)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_queries_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_queries RENAME TO saved_queries_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_queries",
            "CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                query TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_queries (id, name, query, connection_id, database_name, created_at)
             SELECT id, name, query, connection_id, database_name, created_at FROM saved_queries_old"
        ).execute(&pool).await;

        let _ = sqlx::query("DROP TABLE saved_queries_old")
            .execute(&pool)
            .await;
    }

    create_table_schema(
        &pool,
        "saved_queries",
        "CREATE TABLE IF NOT EXISTS saved_queries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            query TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Migration: Check if saved_functions has database_name column
    let sf_sql: String = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='saved_functions'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap_or_default()
    .unwrap_or_default();

    if !sf_sql.contains("database_name") {
        log::info!("Migrating saved_functions schema (adding database_name)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_functions_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_functions RENAME TO saved_functions_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_functions",
            "CREATE TABLE IF NOT EXISTS saved_functions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                function_body TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_functions (id, name, function_body, connection_id, created_at)
             SELECT id, name, function_body, connection_id, created_at FROM saved_functions_old",
        )
        .execute(&pool)
        .await;

        let _ = sqlx::query("DROP TABLE saved_functions_old")
            .execute(&pool)
            .await;
    } else if sf_sql.contains("connections_old") {
        log::info!("Migrating saved_functions schema (fixing stale foreign key)...");
        let _ = sqlx::query("DROP TABLE IF EXISTS saved_functions_old")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE saved_functions RENAME TO saved_functions_old")
            .execute(&pool)
            .await;

        create_table_schema(
            &pool,
            "saved_functions",
            "CREATE TABLE IF NOT EXISTS saved_functions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                function_body TEXT NOT NULL,
                connection_id INTEGER NOT NULL,
                database_name TEXT,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
            );",
        )
        .await?;

        let _ = sqlx::query(
            "INSERT INTO saved_functions (id, name, function_body, connection_id, database_name, created_at)
             SELECT id, name, function_body, connection_id, database_name, created_at FROM saved_functions_old"
        ).execute(&pool).await;

        let _ = sqlx::query("DROP TABLE saved_functions_old")
            .execute(&pool)
            .await;
    }

    create_table_schema(
        &pool,
        "saved_functions",
        "CREATE TABLE IF NOT EXISTS saved_functions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            function_body TEXT NOT NULL,
            connection_id INTEGER NOT NULL,
            database_name TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE
        );",
    )
    .await?;

    // Create table_filters table to store filter configurations per table
    create_table_schema(
        &pool,
        "table_filters",
        "CREATE TABLE IF NOT EXISTS table_filters (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            connection_id INTEGER NOT NULL,
            database_name TEXT NOT NULL,
            table_name TEXT NOT NULL,
            filters_json TEXT NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE,
            UNIQUE(connection_id, database_name, table_name)
        );",
    )
    .await?;

    create_table_schema(
        &pool,
        "app_events",
        "CREATE TABLE IF NOT EXISTS app_events (
            id TEXT PRIMARY KEY,
            timestamp DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            correlation_id TEXT NOT NULL,
            level TEXT NOT NULL,
            event TEXT NOT NULL,
            component TEXT NOT NULL,
            outcome TEXT NOT NULL,
            duration_ms INTEGER,
            rows_affected INTEGER,
            error_code TEXT
        );",
    )
    .await?;
    sqlx::query("DELETE FROM app_events WHERE timestamp < datetime('now', '-7 days')")
        .execute(&pool)
        .await
        .map_err(|_| CoreError::other("Failed to expire application events"))?;

    // Legacy releases stored complete connection URLs in SQLite. After migrating
    // that column away, compact the file so deleted pages cannot retain passwords.
    if needs_migration {
        sqlx::query("VACUUM").execute(&pool).await.map_err(|e| {
            CoreError::from(e).context("Failed to securely finalize credential migration")
        })?;
    }

    Ok(pool)
}

const CONNECTIONS_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS connections (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            db_type TEXT NOT NULL DEFAULT 'mysql',
            host TEXT NOT NULL DEFAULT 'localhost',
            port INTEGER NOT NULL DEFAULT 3306,
            database_name TEXT,
            credential_id TEXT,
            ssl_mode TEXT,
            tls_certificate_id TEXT,
            ssh_enabled INTEGER NOT NULL DEFAULT 0,
            ssh_host TEXT,
            ssh_port INTEGER DEFAULT 22,
            ssh_username TEXT,
            ssh_key_id TEXT,
            ssh_host_key_policy TEXT DEFAULT 'strict',
            ssh_auth_method TEXT NOT NULL DEFAULT 'key',
            environment TEXT NOT NULL DEFAULT 'development',
            read_only INTEGER NOT NULL DEFAULT 0,
            connect_timeout_seconds INTEGER NOT NULL DEFAULT 15,
            query_timeout_seconds INTEGER NOT NULL DEFAULT 120,
            query_row_limit INTEGER NOT NULL DEFAULT 10000,
            query_result_limit_bytes INTEGER NOT NULL DEFAULT 10485760,
            idle_timeout_seconds INTEGER NOT NULL DEFAULT 600,
            ssh_timeout_seconds INTEGER NOT NULL DEFAULT 10,
            cloud_provider TEXT,
            last_opened_at DATETIME,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(credential_id) REFERENCES credentials(id) ON DELETE SET NULL,
            FOREIGN KEY(ssh_key_id) REFERENCES ssh_keys(id) ON DELETE SET NULL,
            FOREIGN KEY(tls_certificate_id) REFERENCES tls_certificates(id) ON DELETE SET NULL
        );";

/// Rebuilds a pre-1.0 `connections` table (single `session` column) in the current
/// schema. Runs in one transaction: if any row fails to copy, nothing changes and startup fails
/// closed instead of dropping the user's saved connections. Credentials embedded in the old
/// strings are not carried over; they must be re-added to the vault.
async fn migrate_legacy_connections(pool: &Pool<Sqlite>) -> CoreResult<()> {
    let fail = |step: &str, e: sqlx::Error| format!("Connection migration failed ({step}): {e}");
    log::info!("Migrating connections to the current schema");

    let mut tx = pool.begin().await.map_err(|e| fail("begin", e))?;
    sqlx::query("DROP TABLE IF EXISTS connections_old")
        .execute(&mut *tx)
        .await
        .map_err(|e| fail("clear stale backup", e))?;
    sqlx::query("ALTER TABLE connections RENAME TO connections_old")
        .execute(&mut *tx)
        .await
        .map_err(|e| fail("rename", e))?;
    sqlx::query(CONNECTIONS_SCHEMA)
        .execute(&mut *tx)
        .await
        .map_err(|e| fail("create table", e))?;

    let old_connections: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, name, session, datetime(created_at) FROM connections_old")
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| fail("read old rows", e))?;

    for (id, name, session, created_at) in &old_connections {
        let (db_type, host, port, database_name) = parse_connection_string(session);
        sqlx::query(
            "INSERT INTO connections (id, name, db_type, host, port, database_name, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(name)
        .bind(&db_type)
        .bind(&host)
        .bind(port)
        .bind(&database_name)
        .bind(created_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| fail("copy row", e))?;
    }

    sqlx::query("DROP TABLE connections_old")
        .execute(&mut *tx)
        .await
        .map_err(|e| fail("drop backup", e))?;
    tx.commit().await.map_err(|e| fail("commit", e))?;
    log::info!(
        "Migrated {} connection(s); their credentials must be re-added to the vault",
        old_connections.len()
    );
    Ok(())
}

/// Adds a column for older installs. "Already exists" is expected and ignored; any other
/// error (locked or read-only database, disk full, …) fails startup.
async fn add_column_if_missing(pool: &Pool<Sqlite>, statement: &str) -> CoreResult<()> {
    match sqlx::query(crate::db::dynamic_sql(statement))
        .execute(pool)
        .await
    {
        Ok(_) => Ok(()),
        Err(e) if e.to_string().contains("duplicate column name") => Ok(()),
        Err(e) => Err(CoreError::from(e).context(format!("Schema migration failed ({statement})"))),
    }
}

async fn create_table_schema(
    pool: &Pool<Sqlite>,
    table_name: &str,
    schema_sql: &str,
) -> CoreResult<()> {
    sqlx::query(crate::db::dynamic_sql(schema_sql))
        .execute(pool)
        .await
        .map_err(|e| {
            CoreError::from(e).context(format!("Failed to create {} table", table_name))
        })?;
    Ok(())
}

/// Parse a legacy connection string to extract components
/// Returns (db_type, host, port, database_name)
fn parse_connection_string(conn_str: &str) -> (String, String, i32, Option<String>) {
    // Format: protocol://[user:pass@]host:port[/database]
    let mut db_type = "mysql".to_string();
    let mut host = "localhost".to_string();
    let mut port = 3306;
    let mut database_name = None;

    // Extract protocol
    if let Some(idx) = conn_str.find("://") {
        let protocol = &conn_str[..idx];
        db_type = match protocol {
            "mysql" => "mysql".to_string(),
            "postgres" | "postgresql" => "postgres".to_string(),
            "sqlite" => "sqlite".to_string(),
            _ => protocol.to_string(),
        };

        // Set default port based on db type
        port = match db_type.as_str() {
            "postgres" => 5432,
            "mysql" => 3306,
            _ => 3306,
        };

        let rest = &conn_str[idx + 3..];

        // For SQLite, the rest is the file path
        if db_type == "sqlite" {
            host = rest.to_string();
            return (db_type, host, 0, None);
        }

        // Remove credentials if present (user:pass@)
        let after_creds = if let Some(at_idx) = rest.rfind('@') {
            &rest[at_idx + 1..]
        } else {
            rest
        };

        // Split on / to get host:port and database
        let parts: Vec<&str> = after_creds.splitn(2, '/').collect();
        let host_port = parts[0];

        if parts.len() > 1 {
            // Remove query params from database name
            let db = parts[1].split('?').next().unwrap_or("");
            if !db.is_empty() {
                database_name = Some(db.to_string());
            }
        }

        // Split host:port
        if let Some(colon_idx) = host_port.rfind(':') {
            host = host_port[..colon_idx].to_string();
            if let Ok(p) = host_port[colon_idx + 1..].parse::<i32>() {
                port = p;
            }
        } else {
            host = host_port.to_string();
        }
    }

    (db_type, host, port, database_name)
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    async fn memory_pool() -> Pool<Sqlite> {
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap()
    }

    async fn legacy_pool() -> Pool<Sqlite> {
        let pool = memory_pool().await;
        // init_db creates the vault tables the new schema references before this migration.
        for table in ["credentials", "ssh_keys", "tls_certificates"] {
            sqlx::query(crate::db::dynamic_sql(format!(
                "CREATE TABLE {table} (id TEXT PRIMARY KEY)"
            )))
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "CREATE TABLE connections (id INTEGER PRIMARY KEY, name TEXT NOT NULL, \
             session TEXT NOT NULL, created_at DATETIME DEFAULT CURRENT_TIMESTAMP)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO connections (id, name, session) VALUES \
             (7, 'prod', 'postgres://u:p@db.example.com:5433/app'), \
             (9, 'local', 'mysql://root@localhost:3306/shop')",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    #[tokio::test]
    async fn migrates_legacy_rows_and_removes_backup() {
        let pool = legacy_pool().await;
        migrate_legacy_connections(&pool).await.unwrap();

        let rows: Vec<(i64, String, String, String, i32, Option<String>)> = sqlx::query_as(
            "SELECT id, name, db_type, host, port, database_name FROM connections ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, 7);
        assert_eq!(rows[0].2, "postgres");
        assert_eq!(rows[0].3, "db.example.com");
        assert_eq!(rows[0].4, 5433);

        let backup: Option<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'connections_old'",
        )
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert!(backup.is_none());
    }

    #[tokio::test]
    async fn failed_copy_rolls_back_and_keeps_legacy_rows() {
        let pool = legacy_pool().await;
        // With a referenced vault table missing, the first row insert fails mid-migration
        // (after the rename and the new table were created).
        sqlx::query("DROP TABLE tls_certificates")
            .execute(&pool)
            .await
            .unwrap();

        let error = migrate_legacy_connections(&pool).await.unwrap_err();
        assert!(
            error.message().contains("copy row"),
            "unexpected failure: {error}"
        );

        let legacy_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM connections")
            .fetch_one(&pool)
            .await
            .unwrap();
        let still_legacy: String = sqlx::query_scalar(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'connections'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(legacy_rows, 2);
        assert!(still_legacy.contains("session"));
    }

    #[tokio::test]
    async fn add_column_ignores_only_duplicates() {
        let pool = memory_pool().await;
        sqlx::query("CREATE TABLE t (a INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        add_column_if_missing(&pool, "ALTER TABLE t ADD COLUMN b TEXT")
            .await
            .unwrap();
        add_column_if_missing(&pool, "ALTER TABLE t ADD COLUMN b TEXT")
            .await
            .unwrap();
        assert!(
            add_column_if_missing(&pool, "ALTER TABLE missing ADD COLUMN c TEXT")
                .await
                .is_err()
        );
    }
}
