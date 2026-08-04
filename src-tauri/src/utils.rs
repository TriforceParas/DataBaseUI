pub fn split_sql_statements(sql: &str, support_backslash_escape: bool) -> Vec<String> {
    let mut stmts = Vec::new();
    let mut current = String::new();
    let mut chars = sql.chars().peekable();

    let mut in_quote = false;
    let mut quote_char = '\0';
    let mut in_line_comment = false;
    let mut in_block_comment = false;

    while let Some(c) = chars.next() {
        if in_line_comment {
            current.push(c);
            if c == '\n' {
                in_line_comment = false;
            }
            continue;
        }

        if in_block_comment {
            current.push(c);
            if c == '*' {
                if let Some(&next_c) = chars.peek() {
                    if next_c == '/' {
                        chars.next();
                        current.push('/');
                        in_block_comment = false;
                    }
                }
            }
            continue;
        }

        if in_quote {
            current.push(c);
            if support_backslash_escape && c == '\\' {
                if let Some(&next_c) = chars.peek() {
                    chars.next();
                    current.push(next_c);
                }
                continue;
            }
            if c == quote_char {
                if let Some(&next_c) = chars.peek() {
                    if next_c == quote_char {
                        chars.next();
                        current.push(next_c);
                        continue;
                    }
                }
                in_quote = false;
            }
            continue;
        }

        match c {
            '-' => {
                current.push(c);
                if let Some(&next_c) = chars.peek() {
                    if next_c == '-' {
                        chars.next();
                        current.push('-');
                        in_line_comment = true;
                    }
                }
            }
            '/' => {
                current.push(c);
                if let Some(&next_c) = chars.peek() {
                    if next_c == '*' {
                        chars.next();
                        current.push('*');
                        in_block_comment = true;
                    }
                }
            }
            '\'' | '"' | '`' => {
                in_quote = true;
                quote_char = c;
                current.push(c);
            }
            ';' => {
                if !current.trim().is_empty() {
                    stmts.push(current.trim().to_string());
                }
                current = String::new();
            }
            _ => current.push(c),
        }
    }

    if !current.trim().is_empty() {
        stmts.push(current.trim().to_string());
    }

    stmts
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
        let statements = split_sql_statements(sql, false);

        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0], "SELECT 'a;b'");
        assert!(statements[1].contains("SELECT \"c;d\""));
        assert!(statements[2].ends_with("SELECT 3"));
    }
}
