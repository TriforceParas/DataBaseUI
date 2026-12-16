use crate::features::engines::Engine;
use crate::models::QueryResult;
use crate::utils::split_sql_statements;
use crate::CoreError;
use crate::CoreResult;

pub const MAX_QUERY_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_QUERY_STATEMENTS: usize = 100;
pub const RELAXED_QUERY_TIMEOUT_SECONDS: u64 = 15 * 60;
pub const RELAXED_QUERY_RESULT_ROWS: usize = 100_000;
pub const RELAXED_QUERY_RESULT_BYTES: usize = 100 * 1024 * 1024;
pub const QUERY_BUDGET_OVERRIDE_CONFIRMATION: &str = "RUN WITH RELAXED LIMITS";
pub const DESTRUCTIVE_QUERY_CONFIRMATION: &str = "EXECUTE DESTRUCTIVE QUERY";
pub const PRODUCTION_QUERY_CONFIRMATION: &str = "RUN WRITE ON PRODUCTION";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuerySafetyConfirmation {
    pub phrase: &'static str,
    pub reason: String,
}

fn result_size_bytes(result: &QueryResult) -> usize {
    result
        .columns
        .iter()
        .map(String::len)
        .chain(result.rows.iter().flatten().map(String::len))
        .fold(0usize, usize::saturating_add)
}

pub fn account_query_result(
    result: &QueryResult,
    total_rows: &mut usize,
    total_bytes: &mut usize,
    row_limit: usize,
    byte_limit: usize,
) -> CoreResult<()> {
    *total_rows = total_rows.saturating_add(result.rows.len());
    *total_bytes = total_bytes.saturating_add(result_size_bytes(result));
    if *total_rows > row_limit {
        return Err(CoreError::blocked(format!(
            "Query result exceeds the configured {row_limit}-row budget"
        )));
    }
    if *total_bytes > byte_limit {
        return Err(CoreError::blocked(format!(
            "Query result exceeds the configured {:.1} MiB budget",
            byte_limit as f64 / (1024.0 * 1024.0)
        )));
    }
    Ok(())
}

fn statement_words(statement: &str) -> Vec<String> {
    #[derive(Clone, Copy)]
    enum Mode {
        Normal,
        SingleQuote,
        DoubleQuote,
        Backtick,
        LineComment,
        BlockComment,
    }

    let mut mode = Mode::Normal;
    let mut chars = statement.chars().peekable();
    let mut current = String::new();
    let mut words = Vec::new();
    while let Some(character) = chars.next() {
        match mode {
            Mode::Normal => match character {
                '\'' => mode = Mode::SingleQuote,
                '"' => mode = Mode::DoubleQuote,
                '`' => mode = Mode::Backtick,
                '-' if chars.peek() == Some(&'-') => {
                    chars.next();
                    mode = Mode::LineComment;
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    mode = Mode::BlockComment;
                }
                value if value.is_ascii_alphanumeric() || value == '_' => {
                    current.push(value.to_ascii_uppercase());
                }
                _ => {
                    if !current.is_empty() {
                        words.push(std::mem::take(&mut current));
                    }
                }
            },
            Mode::SingleQuote => {
                if character == '\'' {
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    } else {
                        mode = Mode::Normal;
                    }
                }
            }
            Mode::DoubleQuote => {
                if character == '"' {
                    mode = Mode::Normal;
                }
            }
            Mode::Backtick => {
                if character == '`' {
                    mode = Mode::Normal;
                }
            }
            Mode::LineComment => {
                if character == '\n' {
                    mode = Mode::Normal;
                }
            }
            Mode::BlockComment => {
                if character == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    mode = Mode::Normal;
                }
            }
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    words
}

/// Conservative lexical gate for read-only sessions. Database-level read-only
/// settings provide the second enforcement layer, including writes hidden in
/// functions or engine-specific syntax.
pub fn is_read_only_statement(statement: &str) -> bool {
    let words = statement_words(statement);
    let Some(first) = words.first().map(String::as_str) else {
        return false;
    };
    if !matches!(
        first,
        "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "VALUES" | "WITH" | "PRAGMA"
    ) {
        return false;
    }
    if first == "PRAGMA" {
        return !statement.contains('=')
            && words.get(1).is_some_and(|pragma| {
                matches!(
                    pragma.as_str(),
                    "TABLE_INFO"
                        | "TABLE_XINFO"
                        | "INDEX_INFO"
                        | "INDEX_LIST"
                        | "FOREIGN_KEY_LIST"
                        | "DATABASE_LIST"
                        | "COMPILE_OPTIONS"
                        | "QUERY_ONLY"
                )
            });
    }
    const WRITE_KEYWORDS: &[&str] = &[
        "INSERT", "UPDATE", "DELETE", "MERGE", "REPLACE", "UPSERT", "CREATE", "ALTER", "DROP",
        "TRUNCATE", "GRANT", "REVOKE", "VACUUM", "ANALYZE", "ATTACH", "DETACH", "REINDEX",
        "CLUSTER", "REFRESH", "CALL", "DO", "COPY", "LOAD", "LOCK", "UNLOCK", "SET", "RESET",
        // `SELECT … INTO new_table` (Postgres, SQL Server) creates a table, and MySQL's
        // `INTO OUTFILE/DUMPFILE` writes files, which a read-only transaction does not stop.
        "INTO", "OUTFILE", "DUMPFILE",
    ];
    !words
        .iter()
        .any(|word| WRITE_KEYWORDS.contains(&word.as_str()))
}

fn destructive_statement_reason(statement: &str) -> Option<&'static str> {
    let words = statement_words(statement);
    if words
        .iter()
        .any(|word| matches!(word.as_str(), "DROP" | "TRUNCATE"))
    {
        return Some(
            "The query contains destructive DDL that can remove an object or all of its rows.",
        );
    }
    if words.iter().any(|word| word == "ALTER") {
        return Some("The query changes database schema and may lock or rewrite an object.");
    }
    if words.iter().any(|word| word == "MERGE") {
        return Some("MERGE can update, insert, or delete many rows and requires explicit review.");
    }
    for (index, word) in words.iter().enumerate() {
        if matches!(word.as_str(), "UPDATE" | "DELETE") {
            let after_write = &words[index + 1..];
            let where_position = after_write.iter().position(|word| word == "WHERE");
            if where_position.is_none() {
                return Some("The query contains an UPDATE or DELETE without a WHERE clause.");
            }
            let after_where = &after_write[where_position.unwrap_or_default() + 1..];
            if after_where.first().is_some_and(|word| word == "TRUE")
                || matches!(after_where, [first, second, ..] if first == "1" && second == "1")
            {
                return Some("The query uses a broad WHERE condition that may affect every row.");
            }
        }
    }
    None
}

pub fn query_safety_confirmation(
    query: &str,
    engine: Engine,
    environment: &str,
) -> Option<QuerySafetyConfirmation> {
    let statements = split_sql_statements(query, engine);
    for statement in &statements {
        if let Some(reason) = destructive_statement_reason(statement) {
            return Some(QuerySafetyConfirmation {
                phrase: DESTRUCTIVE_QUERY_CONFIRMATION,
                reason: reason.to_string(),
            });
        }
    }
    if environment == "production"
        && statements
            .iter()
            .any(|statement| !is_read_only_statement(statement))
    {
        return Some(QuerySafetyConfirmation {
            phrase: PRODUCTION_QUERY_CONFIRMATION,
            reason: "This query writes to a Production connection.".to_string(),
        });
    }
    None
}

pub fn is_read_only_query(query: &str, engine: Engine) -> bool {
    split_sql_statements(query, engine)
        .iter()
        .filter(|statement| !statement.trim().is_empty())
        .all(|statement| is_read_only_statement(statement))
}

#[cfg(test)]
mod tests {
    use super::{
        account_query_result, is_read_only_statement, query_safety_confirmation,
        DESTRUCTIVE_QUERY_CONFIRMATION, PRODUCTION_QUERY_CONFIRMATION,
    };
    use crate::features::engines::Engine;
    use crate::models::QueryResult;

    #[test]
    fn read_only_gate_blocks_writes_and_ignores_literals_and_comments() {
        assert!(is_read_only_statement(
            "/* harmless */ SELECT 'DROP TABLE users' AS example"
        ));
        assert!(is_read_only_statement(
            "WITH ids AS (SELECT id FROM users) SELECT * FROM ids"
        ));
        assert!(!is_read_only_statement(
            "WITH removed AS (DELETE FROM users RETURNING id) SELECT * FROM removed"
        ));
        assert!(!is_read_only_statement(
            "SET default_transaction_read_only = off"
        ));
        assert!(!is_read_only_statement("PRAGMA journal_mode = WAL"));
    }

    #[test]
    fn read_only_gate_blocks_select_into() {
        assert!(!is_read_only_statement(
            "SELECT * FROM users INTO OUTFILE '/tmp/users.csv'"
        ));
        assert!(!is_read_only_statement(
            "SELECT secret FROM keys LIMIT 1 INTO DUMPFILE '/var/www/x.php'"
        ));
        assert!(!is_read_only_statement(
            "SELECT * INTO users_backup FROM users"
        ));
        // The words alone inside literals or identifiers stay allowed.
        assert!(is_read_only_statement(
            "SELECT 'insert into' AS note, intolerance FROM t"
        ));
    }

    #[test]
    fn query_result_budgets_accumulate_across_result_sets() {
        let result = QueryResult {
            columns: vec!["value".into()],
            rows: vec![vec!["12345".into()], vec!["67890".into()]],
        };
        let mut rows = 0;
        let mut bytes = 0;
        account_query_result(&result, &mut rows, &mut bytes, 3, 100).unwrap();
        assert!(account_query_result(&result, &mut rows, &mut bytes, 3, 100).is_err());

        let mut rows = 0;
        let mut bytes = 0;
        assert!(account_query_result(&result, &mut rows, &mut bytes, 10, 5).is_err());
    }

    #[test]
    fn destructive_queries_require_an_explicit_phrase() {
        let unbounded = query_safety_confirmation(
            "UPDATE users SET active = 0",
            Engine::Postgres,
            "development",
        )
        .expect("unbounded update should be detected");
        assert_eq!(unbounded.phrase, DESTRUCTIVE_QUERY_CONFIRMATION);
        assert!(query_safety_confirmation(
            "UPDATE users SET active = 0 WHERE id = 42",
            Engine::Postgres,
            "development"
        )
        .is_none());
        assert!(query_safety_confirmation("DROP TABLE users", Engine::Postgres, "test").is_some());
    }

    #[test]
    fn production_writes_require_a_separate_confirmation() {
        let risk = query_safety_confirmation(
            "UPDATE users SET active = 0 WHERE id = 42",
            Engine::Postgres,
            "production",
        )
        .expect("production write should require confirmation");
        assert_eq!(risk.phrase, PRODUCTION_QUERY_CONFIRMATION);
        assert!(
            query_safety_confirmation("SELECT * FROM users", Engine::Postgres, "production")
                .is_none()
        );
    }
}
