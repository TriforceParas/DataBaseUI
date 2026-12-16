//! SQL completion suggestions (port of `features/sql/completion.ts` and the Monaco provider in
//! `sqlLanguage.ts`). Pure: the editor adapter turns `Suggestion`s into whatever popup it has.
//! Snippet inserts use LSP/Monaco syntax (`${1:table}`, `$0`); an editor without snippet support
//! should flatten them with [`flatten_snippet`].

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use super::completion_data::*;
use super::engines::Engine;

fn engine_functions(engine: Engine) -> impl Iterator<Item = &'static str> {
    let extra = match engine {
        Engine::Postgres => DIALECT_POSTGRES,
        Engine::Mysql => DIALECT_MYSQL,
        Engine::Sqlite => DIALECT_SQLITE,
        Engine::Mssql => DIALECT_MSSQL,
        Engine::Oracle => DIALECT_ORACLE,
    };
    SQL_FUNCTIONS.iter().chain(extra.iter()).copied()
}

const NOT_ALIAS: &[&str] = &[
    "where",
    "join",
    "left",
    "right",
    "inner",
    "outer",
    "full",
    "cross",
    "on",
    "using",
    "group",
    "order",
    "limit",
    "set",
    "values",
    "select",
    "having",
    "union",
    "natural",
    "offset",
    "returning",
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
        let Some(table) = known.get(&caps[2].to_lowercase()) else {
            continue;
        };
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

fn item(
    label: &str,
    description: Option<&str>,
    kind: Kind,
    insert: String,
    snippet: bool,
    sort: String,
) -> Suggestion {
    Suggestion {
        label: label.into(),
        description: description.map(Into::into),
        kind,
        insert,
        snippet,
        sort,
    }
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
    engine: Engine,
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
            let table = refs.get(&qualifier).cloned().or_else(|| {
                tables
                    .iter()
                    .find(|t| t.to_lowercase() == qualifier)
                    .cloned()
            });
            return match table {
                Some(table) => rank(
                    columns_of(&table)
                        .into_iter()
                        .map(|c| item(&c, Some(&table), Kind::Field, c.clone(), false, c.clone()))
                        .collect(),
                    &text[start..offset],
                ),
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
            out.push(item(
                &col,
                Some(table),
                Kind::Field,
                col.clone(),
                false,
                format!("0{col}"),
            ));
        }
    }
    for t in tables {
        out.push(item(
            t,
            Some("table"),
            Kind::Struct,
            t.clone(),
            false,
            format!("1{t}"),
        ));
    }
    for k in SQL_KEYWORDS {
        out.push(item(
            k,
            None,
            Kind::Keyword,
            (*k).into(),
            false,
            format!("2{k}"),
        ));
    }
    for f in engine_functions(engine) {
        out.push(item(
            f,
            Some("function"),
            Kind::Function,
            format!("{f}($0)"),
            true,
            format!("3{f}"),
        ));
    }
    out.push(item(
        "sel",
        Some("SELECT … FROM … LIMIT"),
        Kind::Snippet,
        "SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};".into(),
        true,
        "4sel".into(),
    ));
    out.push(item(
        "cnt",
        Some("SELECT COUNT(*) FROM …"),
        Kind::Snippet,
        "SELECT COUNT(*)\nFROM ${1:table};".into(),
        true,
        "4cnt".into(),
    ));
    out.push(item(
        "join",
        Some("JOIN … ON …"),
        Kind::Snippet,
        "JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = ${4:other}.${5:id}".into(),
        true,
        "4join".into(),
    ));
    rank(out, &text[start..offset])
}

/// How well `label` matches the typed `word` (Monaco filters and orders the list as you type),
/// or `None` when it does not match: the letters must appear in order, and the first one must
/// start the label or a word inside it (`user_id` matches `id`; `orders` does not match `sele`).
pub fn match_score(label: &str, word: &str) -> Option<u8> {
    if word.is_empty() {
        return Some(0);
    }
    let label_lower = label.to_lowercase();
    let word_lower = word.to_lowercase();
    if label == word {
        return Some(5);
    }
    if label_lower == word_lower {
        return Some(4);
    }
    if label_lower.starts_with(&word_lower) {
        return Some(3);
    }
    let chars: Vec<char> = label.chars().collect();
    let lower: Vec<char> = label_lower.chars().collect();
    let wanted: Vec<char> = word_lower.chars().collect();
    let starts_word = |i: usize| {
        i == 0
            || !chars[i - 1].is_alphanumeric()
            || (chars[i].is_uppercase() && chars[i - 1].is_lowercase())
    };
    let mut best = None;
    for first in (0..lower.len()).filter(|&i| lower[i] == wanted[0] && starts_word(i)) {
        let contiguous = lower[first..].starts_with(&wanted);
        let mut next = 1;
        for &c in &lower[first + 1..] {
            if next < wanted.len() && c == wanted[next] {
                next += 1;
            }
        }
        if next == wanted.len() {
            let score = if contiguous { 2 } else { 1 };
            best = best.max(Some(score));
        }
    }
    best
}

/// Keeps the suggestions that match `word`, best match first, then by their sort key.
fn rank(suggestions: Vec<Suggestion>, word: &str) -> Vec<Suggestion> {
    let mut scored: Vec<(u8, Suggestion)> = suggestions
        .into_iter()
        .filter_map(|s| match_score(&s.label, word).map(|score| (score, s)))
        .collect();
    scored.sort_by(|(a, x), (b, y)| {
        b.cmp(a)
            .then_with(|| x.sort.cmp(&y.sort))
            .then_with(|| x.label.cmp(&y.label))
    });
    scored.into_iter().map(|(_, s)| s).collect()
}

/// Replaces snippet tab stops with their placeholder text (`${2:*}` becomes `*`, `$0` vanishes).
pub fn flatten_snippet(snippet: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\$\{\d+:([^}]*)\}|\$\d+").expect("valid regex"));
    re.replace_all(snippet, "$1").into_owned()
}

/// A snippet with its tab stops resolved: the text to insert and, for each `$n` / `${n:text}`,
/// its number and byte range inside that text, in order of appearance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSnippet {
    pub text: String,
    pub stops: Vec<(u32, std::ops::Range<usize>)>,
}

/// Parses LSP snippet syntax (the subset our snippets use: `$n` and `${n:placeholder}`).
pub fn parse_snippet(snippet: &str) -> ParsedSnippet {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\$\{(\d+):([^}]*)\}|\$(\d+)").expect("valid regex"));
    let mut text = String::with_capacity(snippet.len());
    let mut stops = Vec::new();
    let mut last = 0;
    for m in re.captures_iter(snippet) {
        let whole = m.get(0).expect("match");
        text.push_str(&snippet[last..whole.start()]);
        let (n, placeholder) = match (m.get(1), m.get(2), m.get(3)) {
            (Some(n), Some(p), _) => (n.as_str(), p.as_str()),
            (_, _, Some(n)) => (n.as_str(), ""),
            _ => unreachable!("one alternative matched"),
        };
        let start = text.len();
        text.push_str(placeholder);
        stops.push((n.parse().unwrap_or(0), start..text.len()));
        last = whole.end();
    }
    text.push_str(&snippet[last..]);
    ParsedSnippet { text, stops }
}

#[cfg(test)]
mod tests {
    use super::{
        flatten_snippet, match_score, referenced_tables, suggest, word_start, Engine, Kind,
    };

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
        let refs = referenced_tables(
            "SELECT * FROM users u JOIN orders AS o ON o.user_id = u.id WHERE x",
            &tables(),
        );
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
        let s = suggest(sql, offset, Engine::Postgres, &tables(), &cols);
        let labels: Vec<_> = s.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["id", "name"]);
        assert!(s.iter().all(|s| s.kind == Kind::Field));
    }

    #[test]
    fn group_order_matches_monaco() {
        let sql = "SELECT  FROM users";
        let s = suggest(sql, 7, Engine::Mysql, &tables(), &cols);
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
    fn snippets_parse_into_text_and_tab_stops() {
        let p = super::parse_snippet("JOIN ${1:table} ${2:t} ON ${2:t}.id = $0");
        assert_eq!(p.text, "JOIN table t ON t.id = ");
        assert_eq!(
            p.stops,
            vec![(1, 5..10), (2, 11..12), (2, 16..17), (0, 23..23)]
        );
        assert_eq!(
            p.text,
            flatten_snippet("JOIN ${1:table} ${2:t} ON ${2:t}.id = $0")
        );
    }

    #[test]
    fn snippets_become_plain_text_until_we_expand_them() {
        assert_eq!(flatten_snippet("COUNT($0)"), "COUNT()");
        assert_eq!(
            flatten_snippet("SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};"),
            "SELECT *\nFROM table\nLIMIT 100;"
        );
    }

    #[test]
    fn typing_filters_and_ranks_like_monaco() {
        let labels = |sql: &str| -> Vec<String> {
            suggest(sql, sql.len(), Engine::Postgres, &tables(), &cols)
                .into_iter()
                .map(|s| s.label)
                .collect()
        };
        // The screenshot case: tables that do not match the typed word are gone.
        let sele = labels("sele");
        assert_eq!(sele[0], "SELECT");
        assert!(!sele.iter().any(|l| l == "orders" || l == "users"));
        // Prefix matches come before word-inside matches.
        let us = labels("SELECT * FROM orders WHERE us");
        assert_eq!(us[0], "user_id");
        assert!(us.iter().any(|l| l == "users"));
        assert!(us.iter().all(|l| l.to_lowercase().contains('u')));
        // A word inside a name matches; a letter in the middle of a word does not.
        assert!(match_score("user_id", "id").is_some());
        assert!(match_score("orders", "de").is_none());
        assert!(match_score("GROUP_CONCAT", "gc").is_some());
        assert!(match_score("createdAt", "at").is_some());
        assert!(match_score("SELECT", "sele") > match_score("SELECT_X", "slx"));
        // Nothing typed: everything, in the Monaco group order.
        assert_eq!(match_score("anything", ""), Some(0));
    }
}
