//! The "View schema" tab's rows (port of `handleGetTableSchema`).

use dbplus_core::models::ColumnSchema;

pub const COLUMNS: [&str; 5] = ["Column", "Type", "Nullable", "Default", "Key"];

pub fn columns() -> Vec<String> {
    COLUMNS.iter().map(|c| c.to_string()).collect()
}

pub fn rows(schema: &[ColumnSchema]) -> Vec<Vec<String>> {
    schema
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                c.type_name.clone(),
                if c.is_nullable { "YES" } else { "NO" }.into(),
                c.default_value
                    .clone()
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| "NULL".into()),
                if c.is_primary_key {
                    "PRI"
                } else if c.is_unique {
                    "UNI"
                } else {
                    ""
                }
                .into(),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{columns, rows};
    use dbplus_core::models::ColumnSchema;

    fn column(name: &str) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            type_name: "INT".into(),
            is_nullable: false,
            is_primary_key: false,
            is_auto_increment: false,
            is_unique: false,
            default_value: None,
            foreign_key: None,
        }
    }

    #[test]
    fn rows_follow_the_react_columns() {
        assert_eq!(columns(), ["Column", "Type", "Nullable", "Default", "Key"]);
        let mut id = column("id");
        id.is_primary_key = true;
        let mut email = column("email");
        email.is_nullable = true;
        email.is_unique = true;
        email.default_value = Some("x".into());
        let out = rows(&[id, email]);
        assert_eq!(out[0], ["id", "INT", "NO", "NULL", "PRI"]);
        assert_eq!(out[1], ["email", "INT", "YES", "x", "UNI"]);
    }
}
