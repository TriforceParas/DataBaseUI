//! S-03: SQL completion, ported from `src/features/sql/completion.ts` + `sqlLanguage.ts`.
//!
//! The suggestion logic is pure (`suggest`) so it can be unit-tested and moved to dbplus-core in
//! Phase 1; `SqlProvider` is a thin adapter to gpui-component's LSP-shaped `CompletionProvider`.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use gpui_kit::component::input::{CompletionProvider, Rope};
use gpui_kit::{App, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    InsertTextFormat, Position, Range, TextEdit,
};
use regex::Regex;

use crate::completion_data::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialect {
    Postgres,
    Mysql,
    Sqlite,
    Mssql,
    Oracle,
}

impl Dialect {
    fn functions(self) -> impl Iterator<Item = &'static str> {
        let extra = match self {
            Dialect::Postgres => DIALECT_POSTGRES,
            Dialect::Mysql => DIALECT_MYSQL,
            Dialect::Sqlite => DIALECT_SQLITE,
            Dialect::Mssql => DIALECT_MSSQL,
            Dialect::Oracle => DIALECT_ORACLE,
        };
        SQL_FUNCTIONS.iter().chain(extra.iter()).copied()
    }
}

const NOT_ALIAS: &[&str] = &[
    "where", "join", "left", "right", "inner", "outer", "full", "cross", "on", "using", "group",
    "order", "limit", "set", "values", "select", "having", "union", "natural", "offset", "returning",
];

fn clause_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?:from|join|update|into|table)\s+((?:[`"\[]?[\w$]+[`"\]]?\.)?[`"\[]?([\w$]+)[`"\]]?)(?:\s+(?:as\s+)?([A-Za-z_][\w$]*))?"#,
        )
        .expect("valid regex")
    })
}

/// Tables referenced by a statement, keyed by the (lower-cased) name or alias used to qualify columns.
pub fn referenced_tables(sql: &str, known: &[String]) -> HashMap<String, String> {
    let known: HashMap<String, &String> = known.iter().map(|t| (t.to_lowercase(), t)).collect();
    let mut refs = HashMap::new();
    for caps in clause_regex().captures_iter(sql) {
        let Some(table) = known.get(&caps[2].to_lowercase()) else { continue };
        refs.insert(table.to_lowercase(), (*table).clone());
        if let Some(alias) = caps.get(3) {
            let alias = alias.as_str().to_lowercase();
            if !NOT_ALIAS.contains(&alias.as_str()) {
                refs.insert(alias, (*table).clone());
            }
        }
    }
    refs
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Field,
    Struct,
    Keyword,
    Function,
    Snippet,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Suggestion {
    pub label: String,
    pub description: Option<String>,
    pub kind: Kind,
    pub insert: String,
    pub snippet: bool,
    pub sort: String,
}

fn item(label: &str, description: Option<&str>, kind: Kind, insert: String, snippet: bool, sort: String) -> Suggestion {
    Suggestion { label: label.into(), description: description.map(Into::into), kind, insert, snippet, sort }
}

/// Start of the identifier being typed at `offset` (Monaco's `getWordUntilPosition`).
pub fn word_start(text: &str, offset: usize) -> usize {
    let head = &text[..offset];
    head.char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_' || *c == '$')
        .last()
        .map_or(offset, |(i, _)| i)
}

/// The statement that contains `offset` (simple `;` split; the real splitter is C-10).
pub fn statement_at(text: &str, offset: usize) -> &str {
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == ';' {
            if offset <= i + 1 {
                return &text[start..i];
            }
            start = i + 1;
        }
    }
    &text[start..]
}

/// All suggestions at `offset`, in the same groups and order as `sqlLanguage.ts`:
/// columns of referenced tables, tables, keywords, functions, snippets.
pub fn suggest(
    text: &str,
    offset: usize,
    dialect: Dialect,
    tables: &[String],
    columns_of: &dyn Fn(&str) -> Vec<String>,
) -> Vec<Suggestion> {
    let start = word_start(text, offset);
    let refs = referenced_tables(statement_at(text, offset), tables);

    // `alias.` or `table.` -> that table's columns only.
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..start];
    if let Some(prefix) = before.strip_suffix('.') {
        let qualifier: String = prefix
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>()
            .to_lowercase();
        if !qualifier.is_empty() {
            let table = refs
                .get(&qualifier)
                .cloned()
                .or_else(|| tables.iter().find(|t| t.to_lowercase() == qualifier).cloned());
            return match table {
                Some(table) => columns_of(&table)
                    .into_iter()
                    .map(|c| item(&c, Some(&table), Kind::Field, c.clone(), false, c.clone()))
                    .collect(),
                None => Vec::new(),
            };
        }
    }

    let mut referenced: Vec<&String> = refs.values().collect();
    referenced.sort();
    referenced.dedup();

    let mut out = Vec::new();
    for table in referenced {
        for col in columns_of(table) {
            out.push(item(&col, Some(table), Kind::Field, col.clone(), false, format!("0{col}")));
        }
    }
    for t in tables {
        out.push(item(t, Some("table"), Kind::Struct, t.clone(), false, format!("1{t}")));
    }
    for k in SQL_KEYWORDS {
        out.push(item(k, None, Kind::Keyword, (*k).into(), false, format!("2{k}")));
    }
    for f in dialect.functions() {
        out.push(item(f, Some("function"), Kind::Function, format!("{f}($0)"), true, format!("3{f}")));
    }
    out.push(item("sel", Some("SELECT … FROM … LIMIT"), Kind::Snippet, "SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};".into(), true, "4sel".into()));
    out.push(item("cnt", Some("SELECT COUNT(*) FROM …"), Kind::Snippet, "SELECT COUNT(*)\nFROM ${1:table};".into(), true, "4cnt".into()));
    out.push(item("join", Some("JOIN … ON …"), Kind::Snippet, "JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = ${4:other}.${5:id}".into(), true, "4join".into()));
    out
}

// ------------------------------------------------------------------ gpui adapter

fn position_at(text: &str, offset: usize) -> Position {
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..offset].encode_utf16().count() as u32;
    Position { line, character }
}

/// What the editor does today: it inserts `new_text` verbatim. Snippet syntax (`$0`, `${1:x}`) is
/// NOT expanded by gpui-component, so until we build an expansion layer (ED-08) we strip it to
/// plain text and leave the caret after the insertion.
pub fn strip_snippet(snippet: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\$\{\d+:([^}]*)\}|\$\d+").expect("valid regex"));
    re.replace_all(snippet, "$1").into_owned()
}

pub struct SqlProvider {
    pub dialect: Dialect,
    pub tables: Vec<String>,
    pub columns: Rc<dyn Fn(&str) -> Vec<String>>,
}

impl CompletionProvider for SqlProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let text = text.to_string();
        let offset = offset.min(text.len());
        let start = word_start(&text, offset);
        let range = Range { start: position_at(&text, start), end: position_at(&text, offset) };
        let items = suggest(&text, offset, self.dialect, &self.tables, &*self.columns)
            .into_iter()
            .map(|s| CompletionItem {
                label: s.label.clone(),
                kind: Some(match s.kind {
                    Kind::Field => CompletionItemKind::FIELD,
                    Kind::Struct => CompletionItemKind::STRUCT,
                    Kind::Keyword => CompletionItemKind::KEYWORD,
                    Kind::Function => CompletionItemKind::FUNCTION,
                    Kind::Snippet => CompletionItemKind::SNIPPET,
                }),
                detail: s.description.clone(),
                sort_text: Some(s.sort.clone()),
                insert_text_format: Some(InsertTextFormat::PLAIN_TEXT),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range,
                    new_text: if s.snippet { strip_snippet(&s.insert) } else { s.insert.clone() },
                })),
                ..Default::default()
            })
            .collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        // Monaco: triggerCharacters ['.'] plus quick suggestions while typing words.
        new_text.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.') && !new_text.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{referenced_tables, strip_snippet, suggest, word_start, Dialect, Kind};

    fn tables() -> Vec<String> {
        vec!["users".into(), "orders".into()]
    }
    fn cols(t: &str) -> Vec<String> {
        match t {
            "users" => vec!["id".into(), "name".into()],
            "orders" => vec!["id".into(), "user_id".into(), "total".into()],
            _ => vec![],
        }
    }

    #[test]
    fn finds_tables_and_aliases() {
        let refs = referenced_tables("SELECT * FROM users u JOIN orders AS o ON o.user_id = u.id WHERE x", &tables());
        assert_eq!(refs.get("u").map(String::as_str), Some("users"));
        assert_eq!(refs.get("o").map(String::as_str), Some("orders"));
        assert_eq!(refs.get("users").map(String::as_str), Some("users"));
    }

    #[test]
    fn keywords_are_not_aliases() {
        let refs = referenced_tables("SELECT * FROM users WHERE id = 1", &tables());
        assert!(!refs.contains_key("where"));
        let refs = referenced_tables("SELECT * FROM users LEFT JOIN orders ON 1=1", &tables());
        assert!(!refs.contains_key("left"));
    }

    #[test]
    fn alias_dot_gives_only_that_tables_columns() {
        let sql = "SELECT u. FROM users u";
        let offset = sql.find("u.").unwrap() + 2;
        let s = suggest(sql, offset, Dialect::Postgres, &tables(), &cols);
        let labels: Vec<_> = s.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["id", "name"]);
        assert!(s.iter().all(|s| s.kind == Kind::Field));
    }

    #[test]
    fn group_order_matches_monaco() {
        let sql = "SELECT  FROM users";
        let s = suggest(sql, 7, Dialect::Mysql, &tables(), &cols);
        let first_of = |k: Kind| s.iter().position(|x| x.kind == k).unwrap();
        assert!(first_of(Kind::Field) < first_of(Kind::Struct));
        assert!(first_of(Kind::Struct) < first_of(Kind::Keyword));
        assert!(first_of(Kind::Keyword) < first_of(Kind::Function));
        assert!(first_of(Kind::Function) < first_of(Kind::Snippet));
        // dialect-specific function present
        assert!(s.iter().any(|x| x.label == "GROUP_CONCAT"));
        assert!(!s.iter().any(|x| x.label == "STRING_AGG"));
    }

    #[test]
    fn word_start_handles_prefix() {
        assert_eq!(word_start("SELECT na", 9), 7);
        assert_eq!(word_start("SELECT ", 7), 7);
        assert_eq!(word_start("a.b_c$", 6), 2);
    }

    #[test]
    fn snippets_become_plain_text_until_we_expand_them() {
        assert_eq!(strip_snippet("COUNT($0)"), "COUNT()");
        assert_eq!(strip_snippet("SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};"), "SELECT *\nFROM table\nLIMIT 100;");
    }
}
