//! Pure state of a query tab (no GPUI): what a run produced, the messages shown for it, the
//! editor status line and the per-run budget label.

use dbplus_core::features::engines::Engine;
use dbplus_core::models::{Connection, QueryResult};

/// What the last run of a tab produced.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub loading: bool,
    pub sets: Vec<QueryResult>,
    pub error: Option<String>,
    pub duration_ms: Option<u64>,
}

impl Output {
    pub fn has_run(&self) -> bool {
        !self.sets.is_empty() || self.error.is_some() || self.loading
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Ok,
    Error,
    Muted,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    pub severity: Severity,
    pub text: String,
}

/// `"1,234 rows"` / `"1 row"`.
pub fn plural(n: usize, word: &str) -> String {
    format!(
        "{} {word}{}",
        group(n as i64),
        if n == 1 { "" } else { "s" }
    )
}

/// Thousands separators, as `toLocaleString` prints them.
pub fn group(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

/// The Messages tab: one line per statement, the error, and the duration.
pub fn messages(output: &Output) -> Vec<Message> {
    let mut lines = Vec::new();
    if !output.has_run() {
        lines.push(Message {
            severity: Severity::Muted,
            text: "No queries run yet.".into(),
        });
        return lines;
    }
    if output.loading {
        lines.push(Message {
            severity: Severity::Muted,
            text: "Executing…".into(),
        });
        return lines;
    }
    if let Some(error) = &output.error {
        lines.push(Message {
            severity: Severity::Error,
            text: error.clone(),
        });
    } else {
        let many = output.sets.len() > 1;
        for (i, set) in output.sets.iter().enumerate() {
            let prefix = if many {
                format!("Statement {}: ", i + 1)
            } else {
                String::new()
            };
            let body = if set.columns.is_empty() {
                "Completed successfully".to_string()
            } else {
                format!("{} returned", plural(set.rows.len(), "row"))
            };
            lines.push(Message {
                severity: Severity::Ok,
                text: format!("{prefix}{body}"),
            });
        }
    }
    if let Some(ms) = output.duration_ms {
        lines.push(Message {
            severity: Severity::Muted,
            text: format!("Finished in {} ms", group(ms as i64)),
        });
    }
    lines
}

/// Which view a finished run shows: the Messages tab for an error, otherwise the last result set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Set(usize),
    Messages,
}

pub fn view_after_run(output: &Output) -> View {
    if output.error.is_some() {
        View::Messages
    } else {
        View::Set(output.sets.len().saturating_sub(1))
    }
}

/// Splits `QUERY_SAFETY_CONFIRMATION_REQUIRED|phrase|reason` into `(phrase, reason)`.
pub fn parse_safety_confirmation(error: &str) -> Option<(String, String)> {
    let rest = error.strip_prefix("QUERY_SAFETY_CONFIRMATION_REQUIRED|")?;
    let mut parts = rest.splitn(2, '|');
    let phrase = parts.next()?.to_string();
    let reason = parts.next().unwrap_or_default().to_string();
    (!phrase.is_empty()).then_some((phrase, reason))
}

/// `"30s · 1,000 rows · 10 MiB"` (the budget chip in the editor toolbar).
pub fn budget_label(connection: &Connection) -> String {
    format!(
        "{}s · {} rows · {} MiB",
        connection.query_timeout_seconds,
        group(connection.query_row_limit as i64),
        (connection.query_result_limit_bytes as f64 / (1024.0 * 1024.0)).round() as i64
    )
}

/// Editor status line: 1-based line and column of the caret and the number of selected characters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
    pub selected: usize,
}

fn floor_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// `caret` and `anchor` are byte offsets into `text`.
pub fn cursor_info(text: &str, caret: usize, anchor: usize) -> Cursor {
    let caret = caret.min(text.len());
    let before = &text[..floor_boundary(text, caret)];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    let (a, b) = (caret.min(anchor), caret.max(anchor).min(text.len()));
    let selected = text
        .get(floor_boundary(text, a)..floor_boundary(text, b))
        .map_or(0, |s| s.chars().count());
    Cursor {
        line,
        column,
        selected,
    }
}

/// Label of the dialect chip in the status bar (`DIALECT_LABEL`).
pub fn dialect_label(engine: Engine) -> &'static str {
    match engine {
        Engine::Postgres => "PostgreSQL",
        Engine::Mysql => "MySQL",
        Engine::Sqlite => "SQLite",
        Engine::Mssql => "SQL Server",
        Engine::Oracle => "Oracle",
    }
}

/// What Ctrl+Enter runs: the selection when there is one, otherwise the statement under the caret.
/// `None` when there is nothing but whitespace.
pub fn statement_to_run(
    text: &str,
    caret: usize,
    selection: (usize, usize),
    engine: Engine,
) -> Option<String> {
    use dbplus_core::services::sql_split::{split_statements, statement_at, SplitOptions};
    let (a, b) = (selection.0.min(selection.1), selection.0.max(selection.1));
    if a != b {
        let picked = text.get(a..b)?;
        return (!picked.trim().is_empty()).then(|| picked.to_string());
    }
    let statements = split_statements(text, SplitOptions::for_engine(engine));
    statement_at(&statements, caret).map(|s| s.text.clone())
}

/// The statement Run would execute, for the editor tint and gutter bar
/// (`highlightCurrentStatement`): only when the text holds several statements and nothing is
/// selected. Returns the statement's byte range and the zero-based rows it covers.
pub fn current_statement(
    text: &str,
    caret: usize,
    has_selection: bool,
    engine: Engine,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    use dbplus_core::services::sql_split::{split_statements, statement_at, SplitOptions};
    if has_selection {
        return None;
    }
    let statements = split_statements(text, SplitOptions::for_engine(engine));
    if statements.len() < 2 {
        return None;
    }
    let statement = statement_at(&statements, caret)?;
    let first = text[..statement.start].matches('\n').count();
    let last = text[..statement.end].matches('\n').count();
    Some((statement.start..statement.end, first..last + 1))
}

/// One "▶ Run" code lens per statement: the
/// zero-based line of the statement's first character, its byte offset and its text.
pub fn run_lenses(text: &str, engine: Engine) -> Vec<RunLens> {
    use dbplus_core::services::sql_split::{split_statements, SplitOptions};
    split_statements(text, SplitOptions::for_engine(engine))
        .into_iter()
        .map(|s| RunLens {
            line: text[..s.start].matches('\n').count(),
            offset: s.start,
            statement: s.text,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunLens {
    pub line: usize,
    pub offset: usize,
    pub statement: String,
}

/// Number of statements, for the status bar ("2 statements").
pub fn statement_count(text: &str, engine: Engine) -> usize {
    use dbplus_core::services::sql_split::{split_statements, SplitOptions};
    split_statements(text, SplitOptions::for_engine(engine)).len()
}

/// "1 statement" / "3 statements".
pub fn statements_label(count: usize) -> String {
    format!(
        "{count} {}",
        if count == 1 {
            "statement"
        } else {
            "statements"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(columns: &[&str], rows: usize) -> QueryResult {
        QueryResult {
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows: (0..rows).map(|i| vec![i.to_string()]).collect(),
        }
    }

    #[test]
    fn counts_and_numbers_read_like_the_react_output() {
        assert_eq!(plural(1, "row"), "1 row");
        assert_eq!(plural(1234, "row"), "1,234 rows");
        assert_eq!(group(-1000000), "-1,000,000");
    }

    #[test]
    fn messages_describe_each_statement_and_the_duration() {
        let mut out = Output::default();
        assert_eq!(messages(&out)[0].text, "No queries run yet.");
        out.sets = vec![set(&["id"], 3), set(&[], 0)];
        out.duration_ms = Some(1250);
        let lines: Vec<String> = messages(&out).into_iter().map(|m| m.text).collect();
        assert_eq!(
            lines,
            [
                "Statement 1: 3 rows returned",
                "Statement 2: Completed successfully",
                "Finished in 1,250 ms"
            ]
        );
        out.sets.truncate(1);
        assert_eq!(messages(&out)[0].text, "3 rows returned");
        out.error = Some("boom".into());
        assert_eq!(messages(&out)[0].severity, Severity::Error);
        out.loading = true;
        assert_eq!(messages(&out)[0].text, "Executing…");
    }

    #[test]
    fn a_run_shows_its_last_result_or_the_error() {
        let mut out = Output {
            sets: vec![set(&["a"], 1), set(&["b"], 2)],
            ..Output::default()
        };
        assert_eq!(view_after_run(&out), View::Set(1));
        out.error = Some("x".into());
        assert_eq!(view_after_run(&out), View::Messages);
    }

    #[test]
    fn the_safety_prompt_is_parsed_from_the_backend_error() {
        let message =
            "QUERY_SAFETY_CONFIRMATION_REQUIRED|DELETE PRODUCTION|Deletes every row | really";
        assert_eq!(
            parse_safety_confirmation(message),
            Some((
                "DELETE PRODUCTION".into(),
                "Deletes every row | really".into()
            ))
        );
        assert_eq!(parse_safety_confirmation("Query failed: x"), None);
    }

    #[test]
    fn budget_and_dialect_labels() {
        let mut c = crate::workspace::model::test_connection(Engine::Postgres, None);
        c.query_timeout_seconds = 30;
        c.query_row_limit = 1000;
        c.query_result_limit_bytes = 10 * 1024 * 1024;
        assert_eq!(budget_label(&c), "30s · 1,000 rows · 10 MiB");
        assert_eq!(dialect_label(Engine::Mssql), "SQL Server");
    }

    #[test]
    fn the_status_line_counts_lines_columns_and_selection() {
        let text = "select 1;\nselect é;";
        assert_eq!(
            cursor_info(text, 0, 0),
            Cursor {
                line: 1,
                column: 1,
                selected: 0
            }
        );
        let caret = text.len();
        assert_eq!(
            cursor_info(text, caret, caret - 8),
            Cursor {
                line: 2,
                column: 10,
                selected: 7
            }
        );
    }

    #[test]
    fn ctrl_enter_runs_the_selection_or_the_statement_at_the_caret() {
        let text = "select 1;\nselect 2;\n\nselect 3";
        assert_eq!(
            statement_to_run(text, 12, (12, 12), Engine::Sqlite).as_deref(),
            Some("select 2")
        );
        assert_eq!(
            statement_to_run(text, 0, (7, 8), Engine::Sqlite).as_deref(),
            Some("1")
        );
        assert_eq!(statement_to_run("  \n ", 0, (0, 0), Engine::Sqlite), None);
        assert_eq!(statement_to_run("   ", 0, (0, 3), Engine::Sqlite), None);
        assert_eq!(statement_count(text, Engine::Sqlite), 3);
        assert_eq!(statements_label(1), "1 statement");
        assert_eq!(statements_label(3), "3 statements");
    }

    #[test]
    fn the_current_statement_is_tinted_only_with_several_statements() {
        let text = "select 1;\nselect 2,\n  3;\nselect 4";
        let (bytes, rows) = current_statement(text, 14, false, Engine::Sqlite).unwrap();
        assert_eq!(&text[bytes], "select 2,\n  3");
        assert_eq!(rows, 1..3);
        assert_eq!(
            current_statement("select 1", 2, false, Engine::Sqlite),
            None
        );
        assert_eq!(current_statement(text, 14, true, Engine::Sqlite), None);
    }

    #[test]
    fn a_run_lens_sits_on_the_first_line_of_each_statement() {
        let text = "SELECT 1;\n\n  -- totals\n  SELECT count(*)\n  FROM t; SELECT 2";
        let lenses = super::run_lenses(text, Engine::Postgres);
        let at: Vec<(usize, &str)> = lenses
            .iter()
            .map(|l| (l.line, l.statement.as_str()))
            .collect();
        assert_eq!(
            at,
            vec![
                (0, "SELECT 1"),
                (2, "-- totals\n  SELECT count(*)\n  FROM t"),
                (4, "SELECT 2"),
            ]
        );
        assert_eq!(&text[lenses[2].offset..lenses[2].offset + 8], "SELECT 2");
        assert!(super::run_lenses("  \n ", Engine::Mysql).is_empty());
    }
}
