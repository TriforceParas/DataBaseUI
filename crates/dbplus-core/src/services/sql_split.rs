//! Lexer-aware SQL statement splitting for the editor (port of `features/sql/statements.ts`).
//! Semicolons inside string literals, quoted identifiers, comments and Postgres dollar-quoted
//! bodies do not end a statement. Offsets are byte offsets into the input.
//!
//! This is separate from `utils::split_sql_statements`, which the execution and read-only policy
//! paths still use; see the migration tracker (C-10) before merging the two.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlStatement {
    /// Statement text without the terminating semicolon, trimmed.
    pub text: String,
    /// Byte offset of the first non-whitespace character.
    pub start: usize,
    /// Byte offset just past the last character of the statement (before any `;`).
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitOptions {
    /// `\` escapes the next character inside `'…'` and `"…"` (MySQL).
    pub backslash_escapes: bool,
    /// `$$ … $$` / `$tag$ … $tag$` bodies (Postgres).
    pub dollar_quotes: bool,
    /// `[bracketed identifiers]` (SQL Server).
    pub bracket_identifiers: bool,
}

impl SplitOptions {
    pub fn for_engine(engine: &str) -> Self {
        Self {
            backslash_escapes: engine == "mysql",
            dollar_quotes: engine == "postgres",
            bracket_identifiers: engine == "mssql",
        }
    }
}

fn is_blank(text: &str) -> bool {
    // Comment-only text counts as blank, so `-- note` alone is not a statement.
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.find('\n').map_or("", |i| &after[i + 1..]);
        } else if let Some(after) = rest.strip_prefix("/*") {
            match after.find("*/") {
                Some(i) => rest = &after[i + 2..],
                None => return true,
            }
        } else {
            return rest.is_empty();
        }
    }
}

fn dollar_tag(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('$')?;
    let name_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic() || *b == b'_')
        .count();
    (rest.as_bytes().get(name_len) == Some(&b'$')).then(|| &text[..name_len + 2])
}

pub fn split_statements(sql: &str, options: SplitOptions) -> Vec<SqlStatement> {
    let bytes = sql.as_bytes();
    let mut statements = Vec::new();
    let mut segment_start = 0;
    let mut i = 0;

    let mut push = |segment_start: usize, end: usize| {
        let raw = &sql[segment_start..end];
        if !is_blank(raw) {
            let leading = raw.len() - raw.trim_start().len();
            let trailing = raw.len() - raw.trim_end().len();
            statements.push(SqlStatement {
                text: raw.trim().to_string(),
                start: segment_start + leading,
                end: end - trailing,
            });
        }
    };

    while i < bytes.len() {
        let ch = bytes[i];
        let next = bytes.get(i + 1).copied();
        match ch {
            b'-' if next == Some(b'-') => {
                i = sql[i..].find('\n').map_or(sql.len(), |n| i + n + 1);
            }
            b'/' if next == Some(b'*') => {
                i = sql[i + 2..].find("*/").map_or(sql.len(), |n| i + 2 + n + 2);
            }
            b'\'' | b'"' | b'`' => {
                i += 1;
                while i < bytes.len() {
                    let escaped = bytes[i] == b'\\' && ch != b'`' && options.backslash_escapes;
                    let doubled = bytes[i] == ch && bytes.get(i + 1) == Some(&ch);
                    if escaped || doubled {
                        i += 2;
                    } else if bytes[i] == ch {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                i = i.min(sql.len());
            }
            b'[' if options.bracket_identifiers => {
                i = sql[i + 1..].find(']').map_or(sql.len(), |n| i + 1 + n + 1);
            }
            b'$' if options.dollar_quotes => {
                if let Some(tag) = dollar_tag(&sql[i..]) {
                    i = sql[i + tag.len()..]
                        .find(tag)
                        .map_or(sql.len(), |n| i + tag.len() + n + tag.len());
                } else {
                    i += 1;
                }
            }
            b';' => {
                push(segment_start, i);
                i += 1;
                segment_start = i;
            }
            _ => i += 1,
        }
    }
    push(segment_start, sql.len());
    statements
}

/// The statement containing `offset`. A cursor on blank lines or just after a `;` belongs to the
/// nearest preceding statement, which is what users expect from Ctrl+Enter.
pub fn statement_at(statements: &[SqlStatement], offset: usize) -> Option<&SqlStatement> {
    let mut candidate = None;
    for statement in statements {
        if statement.start > offset {
            break;
        }
        candidate = Some(statement);
    }
    candidate.or_else(|| statements.first())
}

#[cfg(test)]
mod tests {
    use super::{split_statements, statement_at, SplitOptions};

    fn texts(sql: &str, engine: &str) -> Vec<String> {
        split_statements(sql, SplitOptions::for_engine(engine))
            .into_iter()
            .map(|s| s.text)
            .collect()
    }

    #[test]
    fn splits_on_semicolons_and_trims() {
        assert_eq!(
            texts("SELECT 1;\n  SELECT 2 ;", "sqlite"),
            ["SELECT 1", "SELECT 2"]
        );
    }

    #[test]
    fn ignores_semicolons_in_strings_identifiers_and_comments() {
        let sql = "SELECT 'a;b', \"c;d\", `e;f` -- x;y\n; /* ;; */ SELECT 2";
        assert_eq!(texts(sql, "mysql").len(), 2);
    }

    #[test]
    fn comment_only_segments_are_not_statements() {
        assert_eq!(
            texts("-- nothing\n; /* x */ ;  ;", "sqlite"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn postgres_dollar_quoted_bodies_stay_whole() {
        let sql = "CREATE FUNCTION f() RETURNS int AS $$ BEGIN RETURN 1; END $$ LANGUAGE plpgsql; SELECT 2";
        let found = texts(sql, "postgres");
        assert_eq!(found.len(), 2);
        assert!(found[0].contains("RETURN 1; END"));
        let tagged = "DO $body$ BEGIN PERFORM 1; END $body$; SELECT 3";
        assert_eq!(texts(tagged, "postgres").len(), 2);
        // Other engines do not treat `$` specially.
        assert!(texts(sql, "sqlite").len() > 2);
    }

    #[test]
    fn mysql_backslash_escapes_only_apply_to_mysql() {
        let sql = r"SELECT 'it\'s;fine'; SELECT 2";
        assert_eq!(texts(sql, "mysql").len(), 2);
        // Postgres: the backslash does not escape, so the string ends at `it\` and the `;` splits.
        assert_eq!(texts(sql, "postgres")[0], r"SELECT 'it\'s");
    }

    #[test]
    fn mssql_bracketed_identifiers() {
        assert_eq!(texts("SELECT [a;b] FROM t; SELECT 2", "mssql").len(), 2);
    }

    #[test]
    fn offsets_are_byte_positions_and_handle_multibyte_text() {
        let sql = "SELECT 'é';  SELECT 2";
        let s = split_statements(sql, SplitOptions::for_engine("sqlite"));
        assert_eq!(&sql[s[0].start..s[0].end], "SELECT 'é'");
        assert_eq!(&sql[s[1].start..s[1].end], "SELECT 2");
    }

    #[test]
    fn statement_at_prefers_the_preceding_statement() {
        let sql = "SELECT 1;\n\nSELECT 2;";
        let s = split_statements(sql, SplitOptions::for_engine("sqlite"));
        assert_eq!(statement_at(&s, 3).unwrap().text, "SELECT 1");
        // cursor on the blank line between them
        assert_eq!(statement_at(&s, 10).unwrap().text, "SELECT 1");
        assert_eq!(statement_at(&s, 14).unwrap().text, "SELECT 2");
        assert_eq!(statement_at(&s, 0).unwrap().text, "SELECT 1");
        assert!(statement_at(&[], 0).is_none());
    }

    #[test]
    fn unterminated_constructs_do_not_panic() {
        for sql in [
            "SELECT 'abc",
            "SELECT /* x",
            "SELECT $$ x",
            "SELECT [x",
            "SELECT 'a\\",
        ] {
            for engine in ["mysql", "postgres", "mssql", "sqlite"] {
                let _ = split_statements(sql, SplitOptions::for_engine(engine));
            }
        }
    }
}
