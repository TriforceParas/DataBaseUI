//! CSV / JSON text of selected rows, and SQL `INSERT`s for table exports (GPUI only).

use dbplus_core::features::engines::Engine;
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Csv,
    Json,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Json => "json",
        }
    }
}

/// Text for `indices` of `rows`. CSV quotes cells containing a comma, quote or newline; JSON is an
/// array of `{column: value}` objects with two-space indentation.
pub fn generate(
    format: Format,
    columns: &[String],
    rows: &[Vec<String>],
    indices: &[usize],
) -> String {
    match format {
        Format::Json => {
            let objects: Vec<serde_json::Map<String, serde_json::Value>> = indices
                .iter()
                .filter_map(|&i| rows.get(i))
                .map(|row| {
                    columns
                        .iter()
                        .zip(row)
                        .map(|(c, v)| (c.clone(), serde_json::Value::String(v.clone())))
                        .collect()
                })
                .collect();
            serde_json::to_string_pretty(&objects).unwrap_or_else(|_| "[]".into())
        }
        Format::Csv => {
            let mut out = columns.join(",");
            out.push('\n');
            let body: Vec<String> = indices
                .iter()
                .filter_map(|&i| rows.get(i))
                .map(|row| {
                    row.iter()
                        .map(|cell| {
                            if cell.contains([',', '"', '\n']) {
                                let mut quoted = String::new();
                                let _ = write!(quoted, "\"{}\"", cell.replace('"', "\"\""));
                                quoted
                            } else {
                                cell.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect();
            out.push_str(&body.join("\n"));
            out
        }
    }
}

/// Whether a column of this SQL type takes unquoted numeric literals.
pub fn is_numeric_type(type_name: &str) -> bool {
    let t = type_name.to_lowercase();
    [
        "int", "decimal", "numeric", "float", "double", "real", "number", "serial",
    ]
    .iter()
    .any(|k| t.contains(k))
        && !t.contains("interval")
        && !t.contains("point")
}

/// One `INSERT` statement per row for `table`, identifiers quoted for `db_type`. "NULL" cells
/// become NULL, values of numeric columns that parse as numbers stay unquoted, the rest are
/// string literals (MySQL also escapes backslashes, which it treats as escapes by default).
pub fn sql_inserts(
    table: &str,
    engine: Engine,
    columns: &[String],
    numeric: &[bool],
    rows: &[Vec<String>],
) -> String {
    use dbplus_core::utils::escape_identifier;
    let head = format!(
        "INSERT INTO {} ({}) VALUES ",
        escape_identifier(table, engine),
        columns
            .iter()
            .map(|c| escape_identifier(c, engine))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut out = String::new();
    for row in rows {
        let values: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, value)| {
                if value == "NULL" {
                    "NULL".to_string()
                } else if numeric.get(i).copied().unwrap_or(false)
                    && value.trim().parse::<f64>().is_ok_and(f64::is_finite)
                {
                    value.trim().to_string()
                } else {
                    let mut escaped = value.replace('\'', "\'\'");
                    if engine == Engine::Mysql {
                        escaped = escaped.replace('\\', "\\\\");
                    }
                    format!("'{escaped}'")
                }
            })
            .collect();
        let _ = writeln!(out, "{head}({});", values.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_inserts_quote_identifiers_and_text_and_keep_numbers_and_null() {
        let columns = vec!["id".to_string(), "note".to_string(), "price".to_string()];
        let rows = vec![
            vec!["1".to_string(), "it's".to_string(), "NULL".to_string()],
            vec!["2".to_string(), "a\\b".to_string(), "9.5".to_string()],
        ];
        let numeric = [true, false, true];
        assert_eq!(
            sql_inserts("t", Engine::Postgres, &columns, &numeric, &rows),
            "INSERT INTO \"t\" (\"id\", \"note\", \"price\") VALUES (1, 'it''s', NULL);\n\
             INSERT INTO \"t\" (\"id\", \"note\", \"price\") VALUES (2, 'a\\b', 9.5);\n"
        );
        let mysql = sql_inserts("t", Engine::Mysql, &columns, &numeric, &rows[1..]);
        assert_eq!(
            mysql,
            "INSERT INTO `t` (`id`, `note`, `price`) VALUES (2, 'a\\\\b', 9.5);\n"
        );
        // A numeric column holding something that is not a number is still quoted.
        let odd = vec![vec!["x".to_string(), "y".to_string(), "1e999".to_string()]];
        assert!(sql_inserts("t", Engine::Sqlite, &columns, &numeric, &odd)
            .ends_with("('x', 'y', '1e999');\n"));
        assert!(is_numeric_type("BIGINT UNSIGNED") && is_numeric_type("numeric(10,2)"));
        assert!(!is_numeric_type("varchar(20)") && !is_numeric_type("interval"));
    }

    fn data() -> (Vec<String>, Vec<Vec<String>>) {
        (
            vec!["id".into(), "note".into()],
            vec![
                vec!["1".into(), "plain".into()],
                vec!["2".into(), "a, \"b\"".into()],
                vec!["3".into(), "NULL".into()],
            ],
        )
    }

    #[test]
    fn csv_quotes_special_cells_and_keeps_the_header() {
        let (c, r) = data();
        assert_eq!(
            generate(Format::Csv, &c, &r, &[0, 1]),
            "id,note\n1,plain\n2,\"a, \"\"b\"\"\""
        );
    }

    #[test]
    fn json_is_an_array_of_objects() {
        let (c, r) = data();
        let text = generate(Format::Json, &c, &r, &[2]);
        assert_eq!(
            text,
            "[\n  {\n    \"id\": \"3\",\n    \"note\": \"NULL\"\n  }\n]"
        );
        assert_eq!(generate(Format::Json, &c, &r, &[]), "[]");
    }
}
