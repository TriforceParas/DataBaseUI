//! Data handling of the edit pane (port of `EditPaneSidebar.tsx` / `useDataMutation.ts`), free of GPUI.

use std::collections::BTreeMap;

/// The selected rows as the JSON view shows them: an array of `{column: value}` objects.
pub fn rows_to_json(columns: &[String], rows: &[Vec<String>]) -> String {
    let list: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let mut object = serde_json::Map::new();
            for (i, column) in columns.iter().enumerate() {
                object.insert(
                    column.clone(),
                    serde_json::Value::String(row.get(i).cloned().unwrap_or_default()),
                );
            }
            serde_json::Value::Object(object)
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".into())
}

/// Rows typed into the JSON view: an array of objects, or one object. Values become text
/// (`null` is the grid's `NULL`). `None` when the text is not JSON of that shape.
pub fn parse_json_rows(text: &str) -> Option<Vec<BTreeMap<String, String>>> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let items = match value {
        serde_json::Value::Array(items) => items,
        other => vec![other],
    };
    items
        .into_iter()
        .map(|item| {
            let serde_json::Value::Object(object) = item else {
                return None;
            };
            Some(
                object
                    .into_iter()
                    .map(|(key, value)| {
                        let text = match value {
                            serde_json::Value::Null => "NULL".to_string(),
                            serde_json::Value::String(s) => s,
                            other => other.to_string(),
                        };
                        (key, text)
                    })
                    .collect(),
            )
        })
        .collect()
}

/// What a submit changes: for each selected grid row, the columns whose text differs from the
/// shown row. `grid_rows[i]` is paired with `submitted[i]`; extra submitted rows are ignored.
pub fn differences(
    columns: &[String],
    grid_rows: &[usize],
    shown: &[Vec<String>],
    submitted: &[BTreeMap<String, String>],
) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (i, new_row) in submitted.iter().enumerate() {
        let (Some(row), Some(old)) = (grid_rows.get(i), shown.get(i)) else {
            continue;
        };
        for (column, value) in new_row {
            let Some(col) = columns.iter().position(|c| c == column) else {
                continue;
            };
            if old.get(col).map(String::as_str) != Some(value.as_str()) {
                out.push((*row, column.clone(), value.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<String> {
        vec!["id".into(), "name".into()]
    }

    #[test]
    fn rows_round_trip_through_json() {
        let rows = vec![
            vec!["1".into(), "ann".into()],
            vec!["2".into(), "NULL".into()],
        ];
        let text = rows_to_json(&cols(), &rows);
        let parsed = parse_json_rows(&text).expect("valid");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["name"], "ann");
        assert_eq!(parsed[1]["name"], "NULL");
    }

    #[test]
    fn json_accepts_one_object_and_rejects_other_shapes() {
        assert_eq!(
            parse_json_rows("{\"id\": 5, \"name\": null}").unwrap()[0]["id"],
            "5"
        );
        assert_eq!(
            parse_json_rows("{\"name\": null}").unwrap()[0]["name"],
            "NULL"
        );
        assert!(parse_json_rows("[1, 2]").is_none());
        assert!(parse_json_rows("not json").is_none());
    }

    #[test]
    fn only_changed_values_are_reported() {
        let shown = vec![
            vec!["1".into(), "ann".into()],
            vec!["2".into(), "bob".into()],
        ];
        let submitted =
            parse_json_rows("[{\"id\":\"1\",\"name\":\"anna\"},{\"id\":\"2\",\"name\":\"bob\"}]")
                .unwrap();
        assert_eq!(
            differences(&cols(), &[7, 9], &shown, &submitted),
            vec![(7, "name".to_string(), "anna".to_string())]
        );
    }
}
