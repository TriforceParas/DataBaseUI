//! The table designer's state and rules.

use super::defaults::{
    default_value_options, is_generated_column_type, supports_auto_increment_default,
};
use crate::features::engines::Engine;
use crate::models::ColumnSchema;
use crate::services::schema_sql::ForeignKeyInput;
use crate::CoreError;
use crate::CoreResult;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnDef {
    pub name: String,
    pub type_name: String,
    pub length: String,
    pub default_value: String,
    pub is_nullable: bool,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
    pub is_unique: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKeyDef {
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
    pub on_delete: String,
    pub on_update: String,
}

impl Default for ForeignKeyDef {
    fn default() -> Self {
        Self {
            column: String::new(),
            ref_table: String::new(),
            ref_column: String::new(),
            on_delete: "NO ACTION".into(),
            on_update: "NO ACTION".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatorState {
    pub table_name: String,
    pub columns: Vec<ColumnDef>,
    pub foreign_keys: Vec<ForeignKeyDef>,
}

/// One edited property of a column.
#[derive(Clone, Debug)]
pub enum ColumnEdit {
    Name(String),
    Type(String),
    Length(String),
    Default(String),
    Nullable(bool),
    PrimaryKey(bool),
    Unique(bool),
}

pub const SIZED_TYPES: [&str; 4] = ["VARCHAR", "CHAR", "DECIMAL", "NUMERIC"];

pub fn takes_length(type_name: &str) -> bool {
    SIZED_TYPES.contains(&type_name)
}

pub fn initial_id_type(engine: Engine) -> &'static str {
    match engine {
        Engine::Mysql | Engine::Mssql => "INT",
        Engine::Postgres => "SERIAL",
        Engine::Sqlite => "INTEGER",
        _ => "NUMBER",
    }
}

pub fn new_column_type(engine: Engine) -> &'static str {
    if engine == Engine::Oracle {
        "VARCHAR2"
    } else {
        "TEXT"
    }
}

/// The type choices per engine, in the order the select shows them.
pub fn column_types(engine: Engine) -> &'static [&'static str] {
    match engine {
        Engine::Mysql => &[
            "INT",
            "BIGINT",
            "SMALLINT",
            "TINYINT",
            "VARCHAR",
            "CHAR",
            "TEXT",
            "MEDIUMTEXT",
            "LONGTEXT",
            "DECIMAL",
            "FLOAT",
            "DOUBLE",
            "BOOLEAN",
            "DATE",
            "DATETIME",
            "TIMESTAMP",
            "TIME",
            "BLOB",
            "JSON",
        ],
        Engine::Postgres => &[
            "INTEGER",
            "BIGINT",
            "SMALLINT",
            "SERIAL",
            "BIGSERIAL",
            "VARCHAR",
            "CHAR",
            "TEXT",
            "NUMERIC",
            "REAL",
            "DOUBLE PRECISION",
            "BOOLEAN",
            "DATE",
            "TIMESTAMP",
            "TIMESTAMPTZ",
            "TIME",
            "BYTEA",
            "JSON",
            "JSONB",
            "UUID",
        ],
        Engine::Sqlite => &["INTEGER", "TEXT", "REAL", "BLOB", "NUMERIC"],
        Engine::Mssql => &[
            "INT",
            "BIGINT",
            "SMALLINT",
            "BIT",
            "NVARCHAR",
            "VARCHAR",
            "NCHAR",
            "TEXT",
            "DECIMAL",
            "FLOAT",
            "DATE",
            "DATETIME2",
            "DATETIMEOFFSET",
            "UNIQUEIDENTIFIER",
            "VARBINARY",
        ],
        _ => &[
            "NUMBER",
            "BINARY_FLOAT",
            "BINARY_DOUBLE",
            "VARCHAR2",
            "NVARCHAR2",
            "CHAR",
            "CLOB",
            "BLOB",
            "RAW",
            "DATE",
            "TIMESTAMP",
            "TIMESTAMP WITH TIME ZONE",
        ],
    }
}

pub fn blank_column(engine: Engine) -> ColumnDef {
    ColumnDef {
        name: String::new(),
        type_name: new_column_type(engine).into(),
        length: String::new(),
        default_value: String::new(),
        is_nullable: true,
        is_primary_key: false,
        is_auto_increment: false,
        is_unique: false,
    }
}

/// A fresh designer: an `id` primary key with a generated default where the engine has one.
pub fn initial_state(engine: Engine) -> CreatorState {
    let generated = matches!(engine, Engine::Mysql | Engine::Postgres | Engine::Sqlite);
    CreatorState {
        table_name: String::new(),
        columns: vec![ColumnDef {
            name: "id".into(),
            type_name: initial_id_type(engine).into(),
            length: String::new(),
            default_value: if generated { "AUTO_INCREMENT" } else { "" }.into(),
            is_nullable: false,
            is_primary_key: true,
            is_auto_increment: generated,
            is_unique: true,
        }],
        foreign_keys: Vec::new(),
    }
}

/// Applies one edit, keeping the default value consistent with the type and constraints
/// (`updateColumn`).
pub fn edit_column(engine: Engine, column: &ColumnDef, edit: ColumnEdit) -> ColumnDef {
    let mut next = column.clone();
    match &edit {
        ColumnEdit::Name(v) => next.name = v.clone(),
        ColumnEdit::Type(v) => next.type_name = v.clone(),
        ColumnEdit::Length(v) => next.length = v.clone(),
        ColumnEdit::Default(v) => next.default_value = v.clone(),
        ColumnEdit::Nullable(v) => next.is_nullable = *v,
        ColumnEdit::PrimaryKey(v) => next.is_primary_key = *v,
        ColumnEdit::Unique(v) => next.is_unique = *v,
    }
    let generated = is_generated_column_type(engine, &next.type_name);
    match &edit {
        ColumnEdit::Type(_) => {
            if generated {
                next.default_value = "AUTO_INCREMENT".into();
                next.is_auto_increment = true;
            } else {
                let still_applies = default_value_options(
                    engine,
                    &next.type_name,
                    next.is_nullable,
                    next.is_primary_key,
                )
                .iter()
                .any(|o| o.value == next.default_value);
                if column.type_name != next.type_name && !still_applies {
                    next.default_value.clear();
                }
                next.is_auto_increment = next.default_value == "AUTO_INCREMENT"
                    && next.is_primary_key
                    && supports_auto_increment_default(engine, &next.type_name);
            }
        }
        ColumnEdit::Nullable(false) if next.default_value == "NULL" => {
            next.default_value.clear();
        }
        ColumnEdit::PrimaryKey(false) if next.default_value == "AUTO_INCREMENT" && !generated => {
            next.default_value.clear();
            next.is_auto_increment = false;
        }
        ColumnEdit::Default(v) => {
            next.is_auto_increment = v == "AUTO_INCREMENT"
                && (generated
                    || (next.is_primary_key
                        && supports_auto_increment_default(engine, &next.type_name)));
        }
        _ => {}
    }
    next
}

/// Type with its length or precision, where the type takes one.
pub fn type_with_length(column: &ColumnDef) -> String {
    let type_name = if column.type_name.is_empty() {
        "TEXT"
    } else {
        &column.type_name
    };
    if takes_length(type_name) && !column.length.is_empty() && column.length != "N/A" {
        format!("{type_name}({})", column.length)
    } else {
        type_name.to_string()
    }
}

/// The columns sent to `create_table`.
pub fn schema_columns(engine: Engine, columns: &[ColumnDef]) -> Vec<ColumnSchema> {
    columns
        .iter()
        .map(|c| {
            let serial = matches!(
                c.type_name.to_uppercase().as_str(),
                "SERIAL" | "BIGSERIAL" | "SMALLSERIAL"
            );
            ColumnSchema {
                name: c.name.clone(),
                type_name: type_with_length(c),
                is_nullable: c.is_nullable,
                is_primary_key: c.is_primary_key,
                is_auto_increment: if engine == Engine::Postgres {
                    serial
                } else {
                    c.is_auto_increment || c.default_value == "AUTO_INCREMENT"
                },
                is_unique: c.is_unique,
                default_value: (!c.default_value.is_empty()).then(|| c.default_value.clone()),
                foreign_key: None,
            }
        })
        .collect()
}

/// Only complete foreign keys are sent.
pub fn foreign_key_inputs(keys: &[ForeignKeyDef]) -> Vec<ForeignKeyInput> {
    keys.iter()
        .filter(|k| !k.column.is_empty() && !k.ref_table.is_empty() && !k.ref_column.is_empty())
        .map(|k| ForeignKeyInput {
            column: k.column.clone(),
            ref_table: k.ref_table.clone(),
            ref_column: k.ref_column.clone(),
            on_delete: k.on_delete.clone(),
            on_update: k.on_update.clone(),
        })
        .collect()
}

/// Whether editing an existing table adds or drops a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaChangeKind {
    AddColumn,
    DropColumn,
}

/// A pending `ALTER TABLE` from the designer in edit mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaChange {
    pub kind: SchemaChangeKind,
    pub table: String,
    pub column: String,
    pub sql: String,
}

/// `name` quoted for `engine`, with embedded quote characters doubled.
fn ident(engine: Engine, name: &str) -> String {
    if engine == Engine::Mysql {
        format!("`{}`", name.replace('`', "``"))
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

/// A plain decimal number (`f64::from_str` also takes `inf` and `NaN`, which are not SQL).
fn is_number(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty()
        && v.parse::<f64>().is_ok()
        && v.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
}

fn default_literal(value: &str) -> String {
    let numeric = is_number(value);
    let keyword = [
        "CURRENT_DATE",
        "CURRENT_TIME",
        "CURRENT_TIMESTAMP",
        "NULL",
        "TRUE",
        "FALSE",
        "gen_random_uuid()",
    ]
    .contains(&value);
    if numeric || keyword {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "''"))
    }
}

/// One column definition as the table designer writes it (`buildColumnDef`).
pub fn column_sql(engine: Engine, column: &ColumnDef) -> String {
    let mut sql = format!(
        "{} {}",
        ident(engine, &column.name),
        type_with_length(column)
    );
    if column.is_primary_key {
        sql.push_str(" PRIMARY KEY");
        if column.default_value == "AUTO_INCREMENT" {
            if engine == Engine::Mysql {
                sql.push_str(" AUTO_INCREMENT");
            } else if engine == Engine::Sqlite && column.type_name == "INTEGER" {
                sql.push_str(" AUTOINCREMENT");
            }
        }
    }
    if !column.is_nullable && !column.is_primary_key {
        sql.push_str(" NOT NULL");
    }
    if column.is_unique && !column.is_primary_key {
        sql.push_str(" UNIQUE");
    }
    if !column.default_value.trim().is_empty() && column.default_value != "AUTO_INCREMENT" {
        sql.push_str(&format!(
            " DEFAULT {}",
            default_literal(&column.default_value)
        ));
    }
    sql
}

/// A backend column as designer state (`handleEditTableSchema`): length split from the type.
pub fn column_from_schema(column: &ColumnSchema) -> ColumnDef {
    let upper = column.type_name.to_uppercase();
    let (base, length) = match upper.find('(') {
        Some(open) => {
            let inner = upper[open + 1..].split(')').next().unwrap_or("");
            let digits: String = inner.chars().take_while(char::is_ascii_digit).collect();
            (upper[..open].trim().to_string(), digits)
        }
        None => (upper, String::new()),
    };
    ColumnDef {
        name: column.name.clone(),
        type_name: base,
        length,
        default_value: column.default_value.clone().unwrap_or_default(),
        is_nullable: column.is_nullable,
        is_primary_key: column.is_primary_key,
        is_auto_increment: column.is_auto_increment,
        is_unique: column.is_unique,
    }
}

/// The `ALTER TABLE` statements for an edit: drops of marked original columns first, then adds
/// of columns that were not there originally.
pub fn schema_changes(
    engine: Engine,
    table: &str,
    original: &[ColumnDef],
    current: &[ColumnDef],
    deleted: &std::collections::HashSet<String>,
) -> CoreResult<Vec<SchemaChange>> {
    let table_sql = ident(engine, table);
    let mut out = Vec::new();
    for column in original.iter().filter(|c| deleted.contains(&c.name)) {
        out.push(SchemaChange {
            kind: SchemaChangeKind::DropColumn,
            table: table.to_string(),
            column: column.name.clone(),
            sql: format!(
                "ALTER TABLE {table_sql} DROP COLUMN {}",
                ident(engine, &column.name)
            ),
        });
    }
    for column in current
        .iter()
        .filter(|c| !original.iter().any(|o| o.name == c.name) && !deleted.contains(&c.name))
    {
        // The length box is free text: hold the type to the same rule as CREATE TABLE.
        crate::services::schema_sql::validate_type_name(&type_with_length(column))?;
        if column.name.trim().is_empty() {
            return Err(CoreError::invalid("Column names cannot be empty"));
        }
        let definition = column_sql(engine, column)
            .replace(" PRIMARY KEY", "")
            .replace(" AUTO_INCREMENT", "")
            .replace(" AUTOINCREMENT", "");
        out.push(SchemaChange {
            kind: SchemaChangeKind::AddColumn,
            table: table.to_string(),
            column: column.name.clone(),
            sql: format!("ALTER TABLE {table_sql} ADD COLUMN {definition}"),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_table_starts_with_an_engine_correct_id() {
        let pg = initial_state(Engine::Postgres);
        assert_eq!(pg.columns[0].type_name, "SERIAL");
        assert_eq!(pg.columns[0].default_value, "AUTO_INCREMENT");
        let mssql = initial_state(Engine::Mssql);
        assert_eq!(mssql.columns[0].default_value, "");
        assert!(!mssql.columns[0].is_auto_increment);
        assert_eq!(
            initial_state(Engine::Sqlite).columns[0].type_name,
            "INTEGER"
        );
    }

    #[test]
    fn changing_the_type_clears_a_default_that_no_longer_fits() {
        let mut col = blank_column(Engine::Mysql);
        col.type_name = "BOOLEAN".into();
        col.default_value = "TRUE".into();
        let col = edit_column(Engine::Mysql, &col, ColumnEdit::Type("TEXT".into()));
        assert_eq!(col.default_value, "");
        let mut keep = blank_column(Engine::Mysql);
        keep.type_name = "INT".into();
        keep.default_value = "0".into();
        assert_eq!(
            edit_column(Engine::Mysql, &keep, ColumnEdit::Type("BIGINT".into())).default_value,
            "0"
        );
    }

    #[test]
    fn serial_types_force_a_generated_identity() {
        let col = blank_column(Engine::Postgres);
        let col = edit_column(Engine::Postgres, &col, ColumnEdit::Type("SERIAL".into()));
        assert_eq!(col.default_value, "AUTO_INCREMENT");
        assert!(col.is_auto_increment);
    }

    #[test]
    fn dropping_nullable_or_primary_key_removes_defaults_that_depend_on_them() {
        let mut col = blank_column(Engine::Mysql);
        col.default_value = "NULL".into();
        assert_eq!(
            edit_column(Engine::Mysql, &col, ColumnEdit::Nullable(false)).default_value,
            ""
        );
        let id = initial_state(Engine::Mysql).columns.remove(0);
        let loose = edit_column(Engine::Mysql, &id, ColumnEdit::PrimaryKey(false));
        assert_eq!(loose.default_value, "");
        assert!(!loose.is_auto_increment);
    }

    #[test]
    fn auto_increment_needs_a_key_on_an_integer_type() {
        let mut col = blank_column(Engine::Mysql);
        col.type_name = "INT".into();
        assert!(
            !edit_column(
                Engine::Mysql,
                &col,
                ColumnEdit::Default("AUTO_INCREMENT".into())
            )
            .is_auto_increment
        );
        col.is_primary_key = true;
        assert!(
            edit_column(
                Engine::Mysql,
                &col,
                ColumnEdit::Default("AUTO_INCREMENT".into())
            )
            .is_auto_increment
        );
    }

    #[test]
    fn lengths_apply_only_to_sized_types() {
        let mut col = blank_column(Engine::Mysql);
        col.type_name = "VARCHAR".into();
        col.length = "255".into();
        assert_eq!(type_with_length(&col), "VARCHAR(255)");
        col.type_name = "INT".into();
        assert_eq!(type_with_length(&col), "INT");
        assert!(takes_length("DECIMAL") && !takes_length("TEXT"));
    }

    #[test]
    fn create_payload_matches_the_react_mapping() {
        let state = initial_state(Engine::Postgres);
        let cols = schema_columns(Engine::Postgres, &state.columns);
        assert!(cols[0].is_auto_increment, "SERIAL implies it on postgres");
        assert_eq!(cols[0].default_value.as_deref(), Some("AUTO_INCREMENT"));
        let mysql = schema_columns(Engine::Mysql, &initial_state(Engine::Mysql).columns);
        assert!(mysql[0].is_auto_increment);
        let keys = vec![
            ForeignKeyDef {
                column: "a".into(),
                ref_table: "t".into(),
                ref_column: "id".into(),
                ..Default::default()
            },
            ForeignKeyDef::default(),
        ];
        assert_eq!(foreign_key_inputs(&keys).len(), 1);
    }

    #[test]
    fn every_engine_lists_types() {
        for e in Engine::ALL {
            assert!(column_types(e).contains(&initial_id_type(e)) || e == Engine::Oracle);
            assert!(column_types(e).contains(&new_column_type(e)));
        }
    }

    #[test]
    fn column_sql_follows_the_designer_rules() {
        let id = initial_state(Engine::Mysql).columns.remove(0);
        assert_eq!(
            column_sql(Engine::Mysql, &id),
            "`id` INT PRIMARY KEY AUTO_INCREMENT"
        );
        let mut name = blank_column(Engine::Postgres);
        name.name = "name".into();
        name.type_name = "VARCHAR".into();
        name.length = "40".into();
        name.is_nullable = false;
        name.is_unique = true;
        name.default_value = "o'neil".into();
        assert_eq!(
            column_sql(Engine::Postgres, &name),
            "\"name\" VARCHAR(40) NOT NULL UNIQUE DEFAULT 'o''neil'"
        );
        name.default_value = "CURRENT_TIMESTAMP".into();
        assert!(column_sql(Engine::Postgres, &name).ends_with("DEFAULT CURRENT_TIMESTAMP"));
        name.default_value = "7".into();
        assert!(column_sql(Engine::Postgres, &name).ends_with("DEFAULT 7"));
        name.default_value = "inf".into();
        assert!(column_sql(Engine::Postgres, &name).ends_with("DEFAULT 'inf'"));
        name.name = "a\"b".into();
        assert!(column_sql(Engine::Postgres, &name).starts_with("\"a\"\"b\" "));
    }

    #[test]
    fn backend_columns_become_designer_columns() {
        let schema = ColumnSchema {
            name: "email".into(),
            type_name: "varchar(255)".into(),
            is_nullable: false,
            is_primary_key: false,
            is_auto_increment: false,
            is_unique: true,
            default_value: Some("x".into()),
            foreign_key: None,
        };
        let c = column_from_schema(&schema);
        assert_eq!(
            (c.type_name.as_str(), c.length.as_str()),
            ("VARCHAR", "255")
        );
        assert_eq!(c.default_value, "x");
    }

    #[test]
    fn edits_become_drops_then_adds() {
        let mut original = vec![blank_column(Engine::Sqlite), blank_column(Engine::Sqlite)];
        original[0].name = "a".into();
        original[1].name = "b".into();
        let mut current = original.clone();
        let mut added = blank_column(Engine::Sqlite);
        added.name = "c".into();
        added.is_primary_key = true;
        current.push(added);
        let deleted: std::collections::HashSet<String> = ["b".to_string()].into();
        let changes = schema_changes(Engine::Sqlite, "t", &original, &current, &deleted).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].kind, SchemaChangeKind::DropColumn);
        assert_eq!(changes[0].sql, "ALTER TABLE \"t\" DROP COLUMN \"b\"");
        assert_eq!(changes[1].sql, "ALTER TABLE \"t\" ADD COLUMN \"c\" TEXT");
        assert!(schema_changes(
            Engine::Sqlite,
            "t",
            &original,
            &original,
            &Default::default()
        )
        .unwrap()
        .is_empty());
        let mut bad = current.clone();
        bad[2].type_name = "VARCHAR".into();
        bad[2].length = "10); DROP TABLE t; --".into();
        assert!(schema_changes(Engine::Sqlite, "t", &original, &bad, &deleted).is_err());
    }
}
