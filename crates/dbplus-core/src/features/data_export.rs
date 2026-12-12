//! CSV / JSON text for copy and export (port of `utils/dataHandlers.ts`), byte-compatible with it.

use crate::models::QueryResult;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    Json,
}

fn csv_cell(cell: &str) -> String {
    if cell.contains(',') || cell.contains('"') || cell.contains('\n') {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a string always serializes")
}

/// `JSON.stringify(rows, null, 2)` for an array of flat string-valued objects. Like a JS object,
/// a repeated column name keeps its first position and takes the last value.
fn json_pretty(columns: &[String], rows: &[&Vec<String>]) -> String {
    if rows.is_empty() {
        return "[]".to_string();
    }
    let objects: Vec<String> = rows
        .iter()
        .map(|row| {
            let mut fields: Vec<(&String, &String)> = Vec::new();
            for (index, column) in columns.iter().enumerate() {
                let Some(value) = row.get(index) else {
                    continue;
                };
                match fields.iter_mut().find(|(name, _)| *name == column) {
                    Some(existing) => existing.1 = value,
                    None => fields.push((column, value)),
                }
            }
            if fields.is_empty() {
                return "  {}".to_string();
            }
            let lines: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("    {}: {}", json_string(name), json_string(value)))
                .collect();
            format!("  {{\n{}\n  }}", lines.join(",\n"))
        })
        .collect();
    format!("[\n{}\n]", objects.join(",\n"))
}

/// Text for the rows at `indices`. Out-of-range indices are skipped.
pub fn generate_data_text(format: ExportFormat, data: &QueryResult, indices: &[usize]) -> String {
    let rows: Vec<&Vec<String>> = indices.iter().filter_map(|&i| data.rows.get(i)).collect();
    match format {
        ExportFormat::Json => json_pretty(&data.columns, &rows),
        ExportFormat::Csv => {
            let header = data.columns.join(",");
            let body: Vec<String> = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| csv_cell(c))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect();
            format!("{header}\n{}", body.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{generate_data_text, ExportFormat};
    use crate::models::QueryResult;

    fn data() -> QueryResult {
        QueryResult {
            columns: vec!["id".into(), "note".into()],
            rows: vec![
                vec!["1".into(), "plain".into()],
                vec!["2".into(), "has, comma".into()],
                vec!["3".into(), "say \"hi\"\nthere".into()],
                vec!["4".into(), "NULL".into()],
            ],
        }
    }

    #[test]
    fn csv_quotes_only_when_needed_and_leaves_the_header_raw() {
        let text = generate_data_text(ExportFormat::Csv, &data(), &[0, 1, 2, 3]);
        assert_eq!(
            text,
            "id,note\n1,plain\n2,\"has, comma\"\n3,\"say \"\"hi\"\"\nthere\"\n4,NULL"
        );
    }

    #[test]
    fn csv_with_no_rows_keeps_the_trailing_newline_like_react() {
        assert_eq!(
            generate_data_text(ExportFormat::Csv, &data(), &[]),
            "id,note\n"
        );
    }

    #[test]
    fn json_matches_json_stringify_with_two_space_indent() {
        let text = generate_data_text(ExportFormat::Json, &data(), &[0, 2]);
        assert_eq!(
            text,
            "[\n  {\n    \"id\": \"1\",\n    \"note\": \"plain\"\n  },\n  {\n    \"id\": \"3\",\n    \"note\": \"say \\\"hi\\\"\\nthere\"\n  }\n]"
        );
        assert_eq!(generate_data_text(ExportFormat::Json, &data(), &[]), "[]");
    }

    #[test]
    fn json_duplicate_columns_keep_first_position_and_last_value() {
        let dup = QueryResult {
            columns: vec!["a".into(), "b".into(), "a".into()],
            rows: vec![vec!["1".into(), "2".into(), "3".into()]],
        };
        assert_eq!(
            generate_data_text(ExportFormat::Json, &dup, &[0]),
            "[\n  {\n    \"a\": \"3\",\n    \"b\": \"2\"\n  }\n]"
        );
    }

    #[test]
    fn out_of_range_indices_are_ignored() {
        assert_eq!(generate_data_text(ExportFormat::Json, &data(), &[99]), "[]");
    }
}
