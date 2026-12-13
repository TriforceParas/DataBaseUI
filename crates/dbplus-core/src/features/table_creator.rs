//! The table designer's state and rules (port of the logic in `editors/TableCreator.tsx`).

use super::defaults::{
    default_value_options, is_generated_column_type, supports_auto_increment_default,
};
use crate::models::ColumnSchema;
use crate::services::schema_sql::ForeignKeyInput;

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

pub fn initial_id_type(engine: &str) -> &'static str {
    match engine {
        "mysql" | "mssql" => "INT",
        "postgres" => "SERIAL",
        "sqlite" => "INTEGER",
        _ => "NUMBER",
    }
}

pub fn new_column_type(engine: &str) -> &'static str {
    if engine == "oracle" {
        "VARCHAR2"
    } else {
        "TEXT"
    }
}

/// The type choices per engine, in the order the select shows them.
pub fn column_types(engine: &str) -> &'static [&'static str] {
    match engine {
        "mysql" => &[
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
        "postgres" => &[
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
        "sqlite" => &["INTEGER", "TEXT", "REAL", "BLOB", "NUMERIC"],
        "mssql" => &[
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

pub fn blank_column(engine: &str) -> ColumnDef {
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
pub fn initial_state(engine: &str) -> CreatorState {
    let generated = matches!(engine, "mysql" | "postgres" | "sqlite");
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
pub fn edit_column(engine: &str, column: &ColumnDef, edit: ColumnEdit) -> ColumnDef {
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
pub fn schema_columns(engine: &str, columns: &[ColumnDef]) -> Vec<ColumnSchema> {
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
                is_auto_increment: if engine == "postgres" {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_table_starts_with_an_engine_correct_id() {
        let pg = initial_state("postgres");
        assert_eq!(pg.columns[0].type_name, "SERIAL");
        assert_eq!(pg.columns[0].default_value, "AUTO_INCREMENT");
        let mssql = initial_state("mssql");
        assert_eq!(mssql.columns[0].default_value, "");
        assert!(!mssql.columns[0].is_auto_increment);
        assert_eq!(initial_state("sqlite").columns[0].type_name, "INTEGER");
    }

    #[test]
    fn changing_the_type_clears_a_default_that_no_longer_fits() {
        let mut col = blank_column("mysql");
        col.type_name = "BOOLEAN".into();
        col.default_value = "TRUE".into();
        let col = edit_column("mysql", &col, ColumnEdit::Type("TEXT".into()));
        assert_eq!(col.default_value, "");
        let mut keep = blank_column("mysql");
        keep.type_name = "INT".into();
        keep.default_value = "0".into();
        assert_eq!(
            edit_column("mysql", &keep, ColumnEdit::Type("BIGINT".into())).default_value,
            "0"
        );
    }

    #[test]
    fn serial_types_force_a_generated_identity() {
        let col = blank_column("postgres");
        let col = edit_column("postgres", &col, ColumnEdit::Type("SERIAL".into()));
        assert_eq!(col.default_value, "AUTO_INCREMENT");
        assert!(col.is_auto_increment);
    }

    #[test]
    fn dropping_nullable_or_primary_key_removes_defaults_that_depend_on_them() {
        let mut col = blank_column("mysql");
        col.default_value = "NULL".into();
        assert_eq!(
            edit_column("mysql", &col, ColumnEdit::Nullable(false)).default_value,
            ""
        );
        let id = initial_state("mysql").columns.remove(0);
        let loose = edit_column("mysql", &id, ColumnEdit::PrimaryKey(false));
        assert_eq!(loose.default_value, "");
        assert!(!loose.is_auto_increment);
    }

    #[test]
    fn auto_increment_needs_a_key_on_an_integer_type() {
        let mut col = blank_column("mysql");
        col.type_name = "INT".into();
        assert!(
            !edit_column("mysql", &col, ColumnEdit::Default("AUTO_INCREMENT".into()))
                .is_auto_increment
        );
        col.is_primary_key = true;
        assert!(
            edit_column("mysql", &col, ColumnEdit::Default("AUTO_INCREMENT".into()))
                .is_auto_increment
        );
    }

    #[test]
    fn lengths_apply_only_to_sized_types() {
        let mut col = blank_column("mysql");
        col.type_name = "VARCHAR".into();
        col.length = "255".into();
        assert_eq!(type_with_length(&col), "VARCHAR(255)");
        col.type_name = "INT".into();
        assert_eq!(type_with_length(&col), "INT");
        assert!(takes_length("DECIMAL") && !takes_length("TEXT"));
    }

    #[test]
    fn create_payload_matches_the_react_mapping() {
        let state = initial_state("postgres");
        let cols = schema_columns("postgres", &state.columns);
        assert!(cols[0].is_auto_increment, "SERIAL implies it on postgres");
        assert_eq!(cols[0].default_value.as_deref(), Some("AUTO_INCREMENT"));
        let mysql = schema_columns("mysql", &initial_state("mysql").columns);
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
        for e in ["mysql", "postgres", "sqlite", "mssql", "oracle"] {
            assert!(column_types(e).contains(&initial_id_type(e)) || e == "oracle");
            assert!(column_types(e).contains(&new_column_type(e)));
        }
    }
}
