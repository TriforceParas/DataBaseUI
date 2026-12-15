/// The statements of `sql` for `engine` ("mysql", "postgres", "sqlite", "mssql", "oracle"):
/// semicolons inside literals, quoted identifiers, comments and Postgres dollar-quoted bodies do
/// not split. Comment-only segments are dropped. Same splitter as the editor.
pub fn split_sql_statements(sql: &str, engine: &str) -> Vec<String> {
    use crate::services::sql_split::{split_statements, SplitOptions};
    split_statements(sql, SplitOptions::for_engine(engine))
        .into_iter()
        .map(|statement| statement.text)
        .collect()
}

/// Escapes a SQL identifier (table name, column name) for safe use in queries.
/// - MySQL uses backticks: `table_name`
/// - SQL Server uses brackets: [table_name]
/// - PostgreSQL, SQLite, and Oracle use double quotes: "table_name"
///
/// Internal quotes are doubled to escape them.
pub fn escape_identifier(name: &str, db_type: &str) -> String {
    match db_type {
        "mysql" => format!("`{}`", name.replace('`', "``")),
        "mssql" => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")), // postgres/sqlite
    }
}

#[cfg(test)]
mod tests {
    use super::{escape_identifier, split_sql_statements};

    #[test]
    fn identifiers_escape_embedded_delimiters() {
        assert_eq!(
            escape_identifier("users` DROP TABLE x", "mysql"),
            "`users`` DROP TABLE x`"
        );
        assert_eq!(
            escape_identifier("users\" DROP TABLE x", "postgres"),
            "\"users\"\" DROP TABLE x\""
        );
        assert_eq!(
            escape_identifier("users] DROP TABLE x", "mssql"),
            "[users]] DROP TABLE x]"
        );
    }

    #[test]
    fn sql_splitter_ignores_semicolons_inside_literals_and_comments() {
        let sql = "SELECT 'a;b'; -- keep ; here\nSELECT \"c;d\"; /* ; */ SELECT 3";
        let statements = split_sql_statements(sql, "sqlite");

        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0], "SELECT 'a;b'");
        assert!(statements[1].contains("SELECT \"c;d\""));
        assert!(statements[2].ends_with("SELECT 3"));
    }
}
