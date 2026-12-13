//! CSV / JSON text of selected rows (port of `utils/dataHandlers.ts`).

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

#[cfg(test)]
mod tests {
    use super::*;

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
