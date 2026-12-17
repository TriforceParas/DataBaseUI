//! Database operations behind the workspace: running SQL (`query`), reading schemas (`schema`),
//! table data and table DDL (`tables`), databases (`databases`), schema import and export
//! (`schema_files`), and row conversion for SQL Server and Oracle (`rows`).

use crate::db::SessionId;
use crate::db::{AppState, PoolWrapper};
use crate::features::engines::Engine;
use crate::models::{ColumnSchema, QueryResult};
use crate::ops::filter::FilterGroup;
#[cfg(test)]
use crate::ops::filter::{FilterCondition, FilterNode};
use crate::services::cell_format;
use crate::services::ddl_sql;
use crate::services::filter_sql::{build_order_by, build_where_clause, SortState};
#[cfg(test)]
use crate::services::query_policy::is_read_only_statement;
use crate::services::query_policy::{
    account_query_result, is_read_only_query, query_safety_confirmation, MAX_QUERY_BYTES,
    MAX_QUERY_STATEMENTS, QUERY_BUDGET_OVERRIDE_CONFIRMATION, RELAXED_QUERY_RESULT_BYTES,
    RELAXED_QUERY_RESULT_ROWS, RELAXED_QUERY_TIMEOUT_SECONDS,
};
use crate::services::schema_sql::{generate_create_table_sql, ForeignKeyInput};
#[cfg(test)]
use crate::services::schema_sql::{normalize_referential_action, validate_type_name};
use crate::utils::{escape_identifier, split_sql_statements};
use crate::{CoreError, CoreResult};
use futures_util::{StreamExt, TryStreamExt};
use serde::Serialize;
use sqlx::{Column, Row};

#[derive(Serialize, Clone, Debug)]
pub struct TableDataResponse {
    pub data: QueryResult,
    pub total_count: i64,
}

macro_rules! process_rows {
    ($rows:expr) => {{
        use crate::services::cell_format::CellText;
        if $rows.is_empty() {
            QueryResult {
                columns: vec![],
                rows: vec![],
            }
        } else {
            let columns: Vec<String> = $rows[0]
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect();
            let rows = $rows
                .iter()
                .map(|row| (0..columns.len()).map(|i| row.cell_text(i)).collect())
                .collect();
            QueryResult { columns, rows }
        }
    }};
}

mod databases;
mod query;
mod rows;
mod schema;
mod schema_files;
mod tables;

pub use databases::*;
pub use query::*;
pub use rows::*;
pub use schema::*;
pub use schema_files::*;
pub use tables::*;

#[cfg(test)]
mod security_tests {
    use super::{
        account_query_result, build_order_by, build_where_clause, is_read_only_statement,
        normalize_referential_action, safe_export_filename, validate_table_page_request,
        validate_type_name, FilterCondition, FilterGroup, FilterNode, QueryResult, SortState,
    };
    use crate::features::engines::Engine;

    #[test]
    fn filter_payloads_are_kept_out_of_query_structure() {
        let filters = FilterGroup {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: vec![FilterNode::Condition(FilterCondition {
                id: "1".into(),
                enabled: true,
                column: "name\" OR 1=1 --".into(),
                operator: "equals".into(),
                value: "'; DROP TABLE users; --".into(),
                value2: String::new(),
                path: String::new(),
            })],
        };

        let (clause, values) = build_where_clause(&filters, Engine::Postgres).unwrap();

        assert_eq!(clause, "WHERE (\"name\"\" OR 1=1 --\" = $1)");
        assert!(!clause.contains("DROP TABLE"));
        assert_eq!(values, vec!["'; DROP TABLE users; --"]);
    }

    #[test]
    fn unsupported_filter_and_sort_tokens_are_rejected() {
        let filters = FilterGroup {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: vec![FilterNode::Condition(FilterCondition {
                id: "1".into(),
                enabled: true,
                column: "id".into(),
                operator: "equals OR 1=1".into(),
                value: "1".into(),
                value2: String::new(),
                path: String::new(),
            })],
        };
        assert!(build_where_clause(&filters, Engine::Sqlite).is_err());

        let sort = Some(SortState {
            column: "id".into(),
            direction: "DESC; DROP TABLE users".into(),
        });
        assert!(build_order_by(&sort, Engine::Sqlite).is_err());
    }

    #[test]
    fn ddl_tokens_and_export_paths_are_constrained() {
        assert!(validate_type_name("VARCHAR(255)").is_ok());
        assert!(validate_type_name("TEXT; DROP TABLE users").is_err());
        assert_eq!(normalize_referential_action("cascade").unwrap(), "CASCADE");
        assert!(normalize_referential_action("CASCADE; DROP TABLE users").is_err());
        assert_eq!(
            safe_export_filename("../../users/passwords", 7),
            "0007_______users_passwords.sql"
        );
    }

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
    fn table_page_sizes_allow_large_bounded_pages() {
        assert!(validate_table_page_request(1, 200, 10_000).is_ok());
        assert!(validate_table_page_request(1, 5_000, 10_000).is_ok());
        assert!(validate_table_page_request(1, 10_000, 10_000).is_ok());
        assert!(validate_table_page_request(1, 10_001, 10_000).is_err());
        assert!(validate_table_page_request(0, 200, 10_000).is_err());
    }
}

#[cfg(test)]
mod export_order_tests {
    use super::schema_export_order;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn referenced_tables_are_written_first() {
        let tables = names(&["empty", "orders", "users"]);
        let refs = vec![vec![], names(&["users"]), vec![]];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 2, 1]);
        assert!(cut.is_empty());
    }

    #[test]
    fn self_references_and_missing_tables_do_not_block() {
        let tables = names(&["tree", "x"]);
        let refs = vec![names(&["tree"]), names(&["not_exported"])];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 1]);
        assert!(cut.is_empty());
    }

    #[test]
    fn a_cycle_is_broken_once_and_reported() {
        let tables = names(&["a", "b", "c"]);
        // a -> b -> a, and c -> a.
        let refs = vec![names(&["b"]), names(&["a"]), names(&["a"])];
        let (order, cut) = schema_export_order(&tables, &refs);
        assert_eq!(order, [0, 1, 2]);
        assert_eq!(cut.into_iter().collect::<Vec<_>>(), [(0, "b".to_string())]);
    }
}
