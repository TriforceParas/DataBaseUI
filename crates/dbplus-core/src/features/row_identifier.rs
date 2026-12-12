//! Which columns identify a row for UPDATE/DELETE (port of `utils/rowIdentifiers.ts`).

use crate::models::ColumnSchema;
use crate::ops::crud::RowIdentifier;

/// Prefer primary-key columns. A table with no primary key falls back to every schema column so
/// the backend can still build a parameterized match.
pub fn get_row_identifier(
    row: &[String],
    result_columns: &[String],
    schema: &[ColumnSchema],
) -> RowIdentifier {
    let primary_keys: Vec<&ColumnSchema> = schema.iter().filter(|c| c.is_primary_key).collect();
    let identifier_columns: Vec<&ColumnSchema> = if primary_keys.is_empty() {
        schema.iter().collect()
    } else {
        primary_keys
    };

    let mut columns = Vec::new();
    let mut values = Vec::new();
    for column in identifier_columns {
        let Some(index) = result_columns.iter().position(|name| name == &column.name) else {
            continue;
        };
        columns.push(column.name.clone());
        values.push(match row.get(index) {
            None => None,
            Some(value) if value == "NULL" => None,
            Some(value) => Some(value.clone()),
        });
    }
    RowIdentifier { columns, values }
}

#[cfg(test)]
mod tests {
    use super::get_row_identifier;
    use crate::models::ColumnSchema;

    fn col(name: &str, pk: bool) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            is_primary_key: pk,
            ..Default::default()
        }
    }
    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn uses_primary_keys_when_present() {
        let id = get_row_identifier(
            &strings(&["7", "bob"]),
            &strings(&["id", "name"]),
            &[col("id", true), col("name", false)],
        );
        assert_eq!(id.columns, ["id"]);
        assert_eq!(id.values, [Some("7".to_string())]);
    }

    #[test]
    fn falls_back_to_all_columns_and_maps_null_text() {
        let id = get_row_identifier(
            &strings(&["NULL", "bob"]),
            &strings(&["a", "name"]),
            &[col("a", false), col("name", false)],
        );
        assert_eq!(id.columns, ["a", "name"]);
        assert_eq!(id.values, [None, Some("bob".to_string())]);
    }

    #[test]
    fn skips_schema_columns_missing_from_the_result() {
        let id = get_row_identifier(
            &strings(&["1"]),
            &strings(&["id"]),
            &[col("id", true), col("gone", true)],
        );
        assert_eq!(id.columns, ["id"]);
    }
}
