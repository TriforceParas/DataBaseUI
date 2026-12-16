//! Editor completion (port of `registerSqlProviders` in `sqlLanguage.ts`): the suggestion logic
//! lives in `dbplus_core::features::completion`; this adapts it to the editor's provider and loads
//! the columns of the tables a statement mentions on demand.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dbplus_core::features::completion::{
    flatten_snippet, referenced_tables, statement_at, suggest, word_start, Kind,
};
use dbplus_core::features::engines::Engine;
use gpui_kit::component::input::{CompletionProvider, Rope};
use gpui_kit::{App, Entity, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    InsertTextFormat, Position, Range as LspRange, TextEdit,
};

use crate::services::Services;
use crate::workspace::session::WorkspaceSession;

/// Tables of the current database and the columns loaded for them so far.
#[derive(Default)]
pub struct Schema {
    pub tables: Vec<String>,
    pub columns: HashMap<String, Vec<String>>,
}

pub type SharedSchema = Rc<RefCell<Schema>>;

fn position_at(text: &str, offset: usize) -> Position {
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..offset].encode_utf16().count() as u32;
    Position { line, character }
}

/// Byte offset clamped to a character boundary.
fn clamp(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Tables of the statement at `offset` whose columns have not been loaded yet.
pub fn missing_columns(text: &str, offset: usize, schema: &Schema) -> Vec<String> {
    let mut tables: Vec<String> = referenced_tables(statement_at(text, offset), &schema.tables)
        .into_values()
        .filter(|t| !schema.columns.contains_key(t))
        .collect();
    tables.sort();
    tables.dedup();
    tables
}

pub struct SqlProvider {
    pub engine: Engine,
    pub session: Entity<WorkspaceSession>,
    pub schema: SharedSchema,
    /// The snippet inserts of the last list offered, so the view can recognise an accepted one
    /// and start its tab stops (ED-08).
    pub offered_snippets: Rc<RefCell<Vec<String>>>,
}

impl CompletionProvider for SqlProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let text = text.to_string();
        let offset = clamp(&text, offset);
        let engine = self.engine;
        let schema = self.schema.clone();
        let offered = self.offered_snippets.clone();
        let wanted = missing_columns(&text, offset, &schema.borrow());
        let session_id = self.session.read(cx).session_id().map(str::to_string);
        let backend = cx.global::<Services>().backend.clone();
        // Columns are fetched once per table; failures are cached as empty so typing stays fast.
        let fetches: Vec<_> = match session_id {
            Some(id) => wanted
                .into_iter()
                .map(|table| {
                    let (id, t) = (id.clone(), table.clone());
                    let task = backend.call(move |s| async move {
                        dbplus_core::ops::db_ops::get_table_schema(&s, id, t).await
                    });
                    (table, task)
                })
                .collect(),
            None => Vec::new(),
        };
        cx.spawn(async move |_| {
            for (table, task) in fetches {
                let names: Vec<String> = task
                    .await
                    .map(|cols| cols.into_iter().map(|c| c.name).collect())
                    .unwrap_or_default();
                schema.borrow_mut().columns.insert(table, names);
            }
            let start = word_start(&text, offset);
            let range = LspRange {
                start: position_at(&text, start),
                end: position_at(&text, offset),
            };
            let schema = schema.borrow();
            let columns = |table: &str| schema.columns.get(table).cloned().unwrap_or_default();
            let suggestions = suggest(&text, offset, engine, &schema.tables, &columns);
            *offered.borrow_mut() = suggestions
                .iter()
                .filter(|s| s.snippet)
                .map(|s| s.insert.clone())
                .collect();
            let items = suggestions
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
                        // The view selects the tab stops once the text is in (ED-08).
                        new_text: if s.snippet {
                            flatten_snippet(&s.insert)
                        } else {
                            s.insert.clone()
                        },
                    })),
                    ..Default::default()
                })
                .collect();
            Ok(CompletionResponse::Array(items))
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        // Monaco: trigger character "." plus quick suggestions while typing a word.
        !new_text.is_empty()
            && new_text
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        Schema {
            tables: vec!["users".into(), "orders".into()],
            columns: HashMap::from([("users".to_string(), vec!["id".to_string()])]),
        }
    }

    #[test]
    fn only_unloaded_tables_of_the_statement_are_fetched() {
        let text = "select * from users u join orders o on 1=1; select 1 from nothing";
        assert_eq!(missing_columns(text, 10, &schema()), ["orders"]);
        assert!(missing_columns("select 1", 3, &schema()).is_empty());
    }

    #[test]
    fn positions_count_utf16_units() {
        assert_eq!(
            position_at("a\nbé😀", 9),
            Position {
                line: 1,
                character: 4
            }
        );
        assert_eq!(clamp("é", 1), 0);
    }
}
