use crate::db::AppState;
pub use crate::filter::*;
use crate::CoreError;
use crate::CoreResult;
use sqlx::Row;

pub async fn save_table_filters(
    state: &AppState,
    connection_id: i64,
    database_name: String,
    table_name: String,
    filters: FilterGroup,
) -> CoreResult<()> {
    if connection_id <= 0
        || database_name.len() > 256
        || table_name.is_empty()
        || table_name.len() > 256
    {
        return Err(CoreError::invalid("Invalid filter target"));
    }
    validate_filter_group(&filters)?;
    let filters_json = serde_json::to_string(&filters)
        .map_err(|_| CoreError::other("Failed to serialize filters"))?;
    if filters_json.len() > 1024 * 1024 {
        return Err(CoreError::invalid(
            "Filter configuration exceeds the 1 MiB safety limit",
        ));
    }

    sqlx::query(
        "INSERT INTO table_filters (connection_id, database_name, table_name, filters_json, updated_at)
         VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP)
         ON CONFLICT(connection_id, database_name, table_name)
         DO UPDATE SET filters_json = excluded.filters_json, updated_at = CURRENT_TIMESTAMP",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&table_name)
    .bind(&filters_json)
    .execute(&state.db)
    .await
    .map_err(|_| CoreError::other("Failed to save filter metadata"))?;
    Ok(())
}

pub async fn get_table_filters(
    state: &AppState,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> CoreResult<FilterGroup> {
    let row = sqlx::query(
        "SELECT filters_json FROM table_filters
         WHERE connection_id = ? AND database_name = ? AND table_name = ?",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&table_name)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| CoreError::other("Failed to load filter metadata"))?;

    let Some(row) = row else {
        return Ok(FilterGroup::empty());
    };
    let group = parse_saved_filter(&row.get::<String, _>("filters_json"))?;
    validate_filter_group(&group)?;
    Ok(group)
}

pub async fn delete_table_filters(
    state: &AppState,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> CoreResult<()> {
    sqlx::query(
        "DELETE FROM table_filters
         WHERE connection_id = ? AND database_name = ? AND table_name = ?",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&table_name)
    .execute(&state.db)
    .await
    .map_err(|_| CoreError::other("Failed to delete filter metadata"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_saved_filter, validate_filter_group, FilterNode};

    #[test]
    fn migrates_legacy_flat_filters_to_version_two_group() {
        let group = parse_saved_filter(
            r#"[{"id":"1","enabled":true,"column":"name","operator":"contains","value":"x"}]"#,
        )
        .unwrap();
        assert_eq!(group.version, 2);
        assert_eq!(group.combinator, "and");
        assert!(matches!(group.children[0], FilterNode::Condition(_)));
        validate_filter_group(&group).unwrap();
    }
}
