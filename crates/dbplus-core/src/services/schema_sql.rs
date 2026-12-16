use crate::features::engines::Engine;
use crate::models::ColumnSchema;
use crate::utils::escape_identifier;
use crate::CoreError;
use crate::CoreResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInput {
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
    pub on_delete: String,
    pub on_update: String,
}

pub fn validate_type_name(type_name: &str) -> CoreResult<()> {
    let value = type_name.trim();
    if is_enum_type(value) {
        return Ok(());
    }
    if value.is_empty()
        || value.len() > 128
        || !value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '_' | ' ' | '(' | ')' | ',' | '.' | '[' | ']')
        })
    {
        return Err(CoreError::invalid(format!(
            "Unsupported or unsafe SQL type: {type_name}"
        )));
    }
    Ok(())
}

/// A MySQL `ENUM('a','b')` / `SET(...)` type as the server reports it. Only plain quoted
/// literals are accepted: every quote is paired (`''` inside a value), and backslashes,
/// semicolons and line breaks are refused, so the type cannot end the statement or open a
/// string differently in another dialect.
fn is_enum_type(value: &str) -> bool {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        regex::Regex::new(r"(?i)^(enum|set)\('(?:[^'\\;\r\n]|'')*'(?:,'(?:[^'\\;\r\n]|'')*')*\)$")
            .expect("valid pattern")
    });
    value.len() <= 4096 && pattern.is_match(value)
}

/// A MariaDB `COLUMN_DEFAULT` in the form MySQL 8 reports it: string defaults unquoted and
/// `current_timestamp()` as `CURRENT_TIMESTAMP`, so `format_default_value` quotes it once.
pub fn normalize_mysql_default(default_value: &str) -> String {
    let value = default_value.trim();
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        return value[1..value.len() - 1].replace("''", "'");
    }
    match value.to_ascii_lowercase().as_str() {
        "current_timestamp()" | "current_timestamp" => "CURRENT_TIMESTAMP".to_string(),
        "curdate()" | "current_date()" => "CURRENT_DATE".to_string(),
        "null" => "NULL".to_string(),
        _ => value.to_string(),
    }
}

pub fn normalize_referential_action(action: &str) -> CoreResult<&'static str> {
    match action.trim().to_ascii_uppercase().as_str() {
        "NO ACTION" => Ok("NO ACTION"),
        "RESTRICT" => Ok("RESTRICT"),
        "CASCADE" => Ok("CASCADE"),
        "SET NULL" => Ok("SET NULL"),
        "SET DEFAULT" => Ok("SET DEFAULT"),
        _ => Err(CoreError::invalid("Unsupported foreign-key action")),
    }
}

pub fn format_default_value(default_value: &str) -> String {
    let is_sql_keyword_or_function = matches!(
        default_value,
        "CURRENT_DATE"
            | "CURRENT_TIME"
            | "CURRENT_TIMESTAMP"
            | "NULL"
            | "TRUE"
            | "FALSE"
            | "gen_random_uuid()"
    );
    let is_number = !default_value.is_empty()
        && default_value.chars().all(|character| {
            character.is_ascii_digit() || matches!(character, '+' | '-' | '.' | 'e' | 'E')
        })
        && default_value.parse::<f64>().is_ok();

    if is_sql_keyword_or_function || is_number {
        default_value.to_string()
    } else {
        format!("'{}'", default_value.replace('\'', "''"))
    }
}

pub fn generate_create_table_sql(
    table_name: &str,
    columns: &[ColumnSchema],
    foreign_keys: &[ForeignKeyInput],
    engine: Engine,
) -> CoreResult<String> {
    if table_name.trim().is_empty() || columns.is_empty() || columns.len() > 256 {
        return Err(CoreError::other(
            "A table must have a name and between 1 and 256 columns",
        ));
    }
    if foreign_keys.len() > 256 {
        return Err(CoreError::other(
            "A table cannot contain more than 256 foreign keys",
        ));
    }

    let columns_sql: Vec<String> = columns
        .iter()
        .map(|column| -> CoreResult<String> {
            validate_type_name(&column.type_name)?;
            if column.name.trim().is_empty() {
                return Err(CoreError::invalid("Column names cannot be empty"));
            }

            let is_postgres_auto = engine == Engine::Postgres
                && (column.is_auto_increment
                    || column.default_value.as_deref() == Some("AUTO_INCREMENT"));
            let type_name = if is_postgres_auto {
                match column.type_name.to_lowercase().as_str() {
                    "integer" | "int" | "int4" | "serial" => "SERIAL".to_string(),
                    "bigint" | "int8" | "bigserial" => "BIGSERIAL".to_string(),
                    "smallint" | "int2" => "SMALLSERIAL".to_string(),
                    _ => column.type_name.clone(),
                }
            } else {
                column.type_name.clone()
            };

            let mut definition =
                format!("{} {}", escape_identifier(&column.name, engine), type_name);
            if !column.is_nullable && !is_postgres_auto {
                definition.push_str(" NOT NULL");
            }
            if !is_postgres_auto {
                if let Some(default_value) = &column.default_value {
                    if !default_value.is_empty()
                        && default_value != "AUTO_INCREMENT"
                        && !default_value.starts_with("nextval")
                        && !default_value.contains("::")
                    {
                        let value = format_default_value(default_value);
                        definition.push_str(&format!(" DEFAULT {value}"));
                    }
                }
            }
            if column.is_primary_key {
                definition.push_str(" PRIMARY KEY");
            }
            if column.is_auto_increment && engine == Engine::Mysql {
                definition.push_str(" AUTO_INCREMENT");
            }
            if column.is_unique && !column.is_primary_key {
                definition.push_str(" UNIQUE");
            }
            Ok(definition)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut definitions = columns_sql;
    for foreign_key in foreign_keys {
        if foreign_key.column.trim().is_empty()
            || foreign_key.ref_table.trim().is_empty()
            || foreign_key.ref_column.trim().is_empty()
        {
            return Err(CoreError::invalid(
                "Foreign-key identifiers cannot be empty",
            ));
        }
        definitions.push(format!(
            "FOREIGN KEY ({}) REFERENCES {}({}) ON DELETE {} ON UPDATE {}",
            escape_identifier(&foreign_key.column, engine),
            escape_identifier(&foreign_key.ref_table, engine),
            escape_identifier(&foreign_key.ref_column, engine),
            normalize_referential_action(&foreign_key.on_delete)?,
            normalize_referential_action(&foreign_key.on_update)?,
        ));
    }

    Ok(format!(
        "CREATE TABLE IF NOT EXISTS {} (\n    {}\n);",
        escape_identifier(table_name, engine),
        definitions.join(",\n    ")
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        format_default_value, normalize_mysql_default, normalize_referential_action,
        validate_type_name,
    };

    #[test]
    fn server_enum_types_are_accepted_only_with_plain_quoted_values() {
        assert!(validate_type_name("enum('a','b')").is_ok());
        assert!(validate_type_name("set('it''s','x y')").is_ok());
        assert!(validate_type_name("ENUM('a')").is_ok());
        assert!(validate_type_name("enum('a'); DROP TABLE t; --')").is_err());
        assert!(validate_type_name("enum('a\\'),x')").is_err());
        assert!(validate_type_name("enum('a',b)").is_err());
        assert!(validate_type_name("enum('a'").is_err());
        assert!(validate_type_name("enum('a')) ; ('b')").is_err());
    }

    #[test]
    fn mariadb_defaults_are_unquoted_once() {
        assert_eq!(normalize_mysql_default("'abc'"), "abc");
        assert_eq!(normalize_mysql_default("'it''s'"), "it's");
        assert_eq!(
            normalize_mysql_default("current_timestamp()"),
            "CURRENT_TIMESTAMP"
        );
        assert_eq!(normalize_mysql_default("NULL"), "NULL");
        assert_eq!(normalize_mysql_default("0"), "0");
        assert_eq!(
            format_default_value(&normalize_mysql_default("'it''s'")),
            "'it''s'"
        );
    }

    #[test]
    fn ddl_tokens_are_constrained() {
        assert!(validate_type_name("VARCHAR(255)").is_ok());
        assert!(validate_type_name("TEXT; DROP TABLE users").is_err());
        assert_eq!(normalize_referential_action("cascade").unwrap(), "CASCADE");
        assert!(normalize_referential_action("CASCADE; DROP TABLE users").is_err());
    }

    #[test]
    fn default_values_distinguish_allowlisted_expressions_from_literals() {
        assert_eq!(format_default_value("CURRENT_DATE"), "CURRENT_DATE");
        assert_eq!(format_default_value("CURRENT_TIME"), "CURRENT_TIME");
        assert_eq!(
            format_default_value("gen_random_uuid()"),
            "gen_random_uuid()"
        );
        assert_eq!(format_default_value("-12.5"), "-12.5");
        assert_eq!(format_default_value("hello"), "'hello'");
        assert_eq!(
            format_default_value("gen_random_uuid(); DROP TABLE users"),
            "'gen_random_uuid(); DROP TABLE users'"
        );
    }
}
