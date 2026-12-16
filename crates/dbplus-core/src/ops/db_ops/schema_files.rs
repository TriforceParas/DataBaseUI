use super::*;

pub const MAX_SCHEMA_IMPORT_FILES: usize = 1_000;

pub const MAX_SCHEMA_FILE_BYTES: u64 = 10 * 1024 * 1024;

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

/// Decides whether the app may read or write a filesystem path; the app answers from the folder
/// the user picked.
pub type PathAuthorizer = dyn Fn(&std::path::Path) -> bool + Send + Sync;

pub async fn export_schema(
    state: &AppState,
    is_allowed: &PathAuthorizer,
    session: SessionId,
    directory_path: String,
) -> CoreResult<String> {
    use std::fs;
    use std::path::Path;

    let pool = crate::db::get_connection(state, &session).await?;

    let engine = pool.engine();

    let tables = get_tables(state, session.clone()).await?;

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
        let schema = match get_table_schema(state, session.clone(), table.clone()).await {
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
    session: SessionId,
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

    let pool = crate::db::get_write_connection(state, &session).await?;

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
