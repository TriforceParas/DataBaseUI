//! Default-value choices in the table designer.

use crate::features::engines::Engine;
use regex::Regex;
use std::sync::OnceLock;

pub const CUSTOM_DEFAULT_VALUE: &str = "_CUSTOM_";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultValueOption {
    pub value: &'static str,
    pub label: &'static str,
}

const fn opt(value: &'static str, label: &'static str) -> DefaultValueOption {
    DefaultValueOption { value, label }
}

const INTEGER_TYPES: &[&str] = &[
    "INT",
    "INTEGER",
    "BIGINT",
    "SMALLINT",
    "TINYINT",
    "SERIAL",
    "BIGSERIAL",
    "SMALLSERIAL",
];
const OTHER_NUMERIC_TYPES: &[&str] = &[
    "DECIMAL",
    "NUMERIC",
    "REAL",
    "FLOAT",
    "DOUBLE",
    "DOUBLE PRECISION",
    "NUMBER",
    "BINARY_FLOAT",
    "BINARY_DOUBLE",
];
const BOOLEAN_TYPES: &[&str] = &["BOOLEAN", "BOOL", "BIT"];
const DATE_TIME_TYPES: &[&str] = &[
    "DATETIME",
    "DATETIME2",
    "DATETIMEOFFSET",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "TIMESTAMP WITH TIME ZONE",
];

/// Upper-cased type with any trailing `(length)` removed.
pub fn normalize_column_type(column_type: &str) -> String {
    static TRAILING: OnceLock<Regex> = OnceLock::new();
    let re = TRAILING.get_or_init(|| Regex::new(r"\s*\([^)]*\)\s*$").expect("valid regex"));
    re.replace(&column_type.trim().to_uppercase(), "")
        .into_owned()
}

pub fn is_generated_column_type(engine: Engine, column_type: &str) -> bool {
    engine == Engine::Postgres
        && matches!(
            normalize_column_type(column_type).as_str(),
            "SERIAL" | "BIGSERIAL" | "SMALLSERIAL"
        )
}

pub fn supports_auto_increment_default(engine: Engine, column_type: &str) -> bool {
    let kind = normalize_column_type(column_type);
    if !INTEGER_TYPES.contains(&kind.as_str()) {
        return false;
    }
    if engine == Engine::Sqlite {
        return kind == "INTEGER";
    }
    engine == Engine::Mysql || engine == Engine::Postgres
}

pub fn default_value_options(
    engine: Engine,
    column_type: &str,
    is_nullable: bool,
    is_primary_key: bool,
) -> Vec<DefaultValueOption> {
    let kind = normalize_column_type(column_type);
    let kind = kind.as_str();
    if is_generated_column_type(engine, kind) {
        return vec![opt("AUTO_INCREMENT", "Generated identity (SERIAL)")];
    }
    let mut options = vec![opt("", "None")];
    if is_nullable {
        options.push(opt("NULL", "NULL"));
    }
    if is_primary_key && supports_auto_increment_default(engine, kind) {
        options.push(opt(
            "AUTO_INCREMENT",
            match engine {
                Engine::Postgres => "Generated identity (SERIAL)",
                Engine::Sqlite => "AUTOINCREMENT",
                _ => "AUTO_INCREMENT",
            },
        ));
    }
    if BOOLEAN_TYPES.contains(&kind) {
        if engine == Engine::Mssql {
            options.extend([opt("0", "0 (False)"), opt("1", "1 (True)")]);
        } else {
            options.extend([opt("TRUE", "TRUE"), opt("FALSE", "FALSE")]);
        }
    } else if INTEGER_TYPES.contains(&kind) || OTHER_NUMERIC_TYPES.contains(&kind) {
        options.extend([opt("0", "0"), opt("1", "1")]);
    }
    if kind == "DATE" {
        options.push(opt("CURRENT_DATE", "CURRENT_DATE"));
    }
    if kind == "TIME" {
        options.push(opt("CURRENT_TIME", "CURRENT_TIME"));
    }
    if DATE_TIME_TYPES.contains(&kind) {
        options.push(opt("CURRENT_TIMESTAMP", "CURRENT_TIMESTAMP"));
    }
    if matches!(kind, "UUID" | "UNIQUEIDENTIFIER") && engine == Engine::Postgres {
        options.push(opt("gen_random_uuid()", "gen_random_uuid()"));
    }
    if matches!(kind, "JSON" | "JSONB") {
        options.extend([
            opt("{}", "{} (Empty object)"),
            opt("[]", "[] (Empty array)"),
        ]);
    }
    options.push(opt(CUSTOM_DEFAULT_VALUE, "Custom value…"));
    options
}

#[cfg(test)]
mod tests {
    use super::{default_value_options, normalize_column_type, supports_auto_increment_default};
    use crate::features::engines::Engine;

    fn values(engine: Engine, kind: &str, nullable: bool, pk: bool) -> Vec<&'static str> {
        default_value_options(engine, kind, nullable, pk)
            .into_iter()
            .map(|o| o.value)
            .collect()
    }

    #[test]
    fn normalizes_length_suffixes() {
        assert_eq!(normalize_column_type(" varchar(255) "), "VARCHAR");
        assert_eq!(normalize_column_type("numeric (10, 2)"), "NUMERIC");
        assert_eq!(
            normalize_column_type("timestamp with time zone"),
            "TIMESTAMP WITH TIME ZONE"
        );
    }

    #[test]
    fn postgres_serial_is_a_single_generated_option() {
        let options = default_value_options(Engine::Postgres, "serial", false, true);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].value, "AUTO_INCREMENT");
    }

    #[test]
    fn primary_key_integers_offer_auto_increment_per_engine() {
        assert!(supports_auto_increment_default(Engine::Mysql, "INT"));
        assert!(supports_auto_increment_default(Engine::Sqlite, "INTEGER"));
        assert!(!supports_auto_increment_default(Engine::Sqlite, "BIGINT"));
        assert!(!supports_auto_increment_default(Engine::Mssql, "INT"));
        let sqlite = default_value_options(Engine::Sqlite, "INTEGER", false, true);
        assert_eq!(sqlite[1].label, "AUTOINCREMENT");
        assert_eq!(
            default_value_options(Engine::Mysql, "INT", false, true)[1].label,
            "AUTO_INCREMENT"
        );
        assert_eq!(
            default_value_options(Engine::Postgres, "INTEGER", false, true)[1].label,
            "Generated identity (SERIAL)"
        );
    }

    #[test]
    fn option_lists_by_type() {
        assert_eq!(
            values(Engine::Mysql, "VARCHAR(20)", true, false),
            ["", "NULL", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Postgres, "boolean", false, false),
            ["", "TRUE", "FALSE", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Mssql, "BIT", false, false),
            ["", "0", "1", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Mysql, "DECIMAL(5,2)", false, false),
            ["", "0", "1", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Mysql, "DATE", false, false),
            ["", "CURRENT_DATE", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Mysql, "TIME", false, false),
            ["", "CURRENT_TIME", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Postgres, "timestamptz", false, false),
            ["", "CURRENT_TIMESTAMP", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Postgres, "uuid", false, false),
            ["", "gen_random_uuid()", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Mysql, "uuid", false, false),
            ["", "_CUSTOM_"]
        );
        assert_eq!(
            values(Engine::Postgres, "jsonb", true, false),
            ["", "NULL", "{}", "[]", "_CUSTOM_"]
        );
    }
}
