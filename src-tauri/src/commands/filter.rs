use crate::db::AppState;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use tauri::State;

const MAX_FILTER_NODES: usize = 50;
const MAX_FILTER_DEPTH: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterCondition {
    pub id: String,
    pub enabled: bool,
    pub column: String,
    pub operator: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub value2: String,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterGroup {
    #[serde(default = "filter_version")]
    pub version: u8,
    pub id: String,
    pub enabled: bool,
    pub combinator: String,
    pub children: Vec<FilterNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum FilterNode {
    Condition(FilterCondition),
    Group(FilterGroup),
}

#[derive(Debug, Clone, Deserialize)]
struct LegacyFilterCondition {
    id: String,
    enabled: bool,
    column: String,
    operator: String,
    value: String,
}

fn filter_version() -> u8 {
    2
}

impl FilterGroup {
    pub fn empty() -> Self {
        Self {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: Vec::new(),
        }
    }
}

fn parse_saved_filter(json: &str) -> Result<FilterGroup, String> {
    if let Ok(group) = serde_json::from_str::<FilterGroup>(json) {
        return Ok(group);
    }
    let legacy = serde_json::from_str::<Vec<LegacyFilterCondition>>(json)
        .map_err(|_| "Saved filter data is invalid".to_string())?;
    Ok(FilterGroup {
        version: 2,
        id: "root".into(),
        enabled: true,
        combinator: "and".into(),
        children: legacy
            .into_iter()
            .map(|condition| {
                FilterNode::Condition(FilterCondition {
                    id: condition.id,
                    enabled: condition.enabled,
                    column: condition.column,
                    operator: condition.operator,
                    value: condition.value,
                    value2: String::new(),
                    path: String::new(),
                })
            })
            .collect(),
    })
}

pub(crate) fn validate_filter_group(group: &FilterGroup) -> Result<(), String> {
    fn visit(group: &FilterGroup, depth: usize, nodes: &mut usize) -> Result<(), String> {
        if depth > MAX_FILTER_DEPTH
            || group.id.is_empty()
            || group.id.len() > 128
            || !matches!(group.combinator.as_str(), "and" | "or")
        {
            return Err("Invalid filter group".into());
        }
        for child in &group.children {
            *nodes += 1;
            if *nodes > MAX_FILTER_NODES {
                return Err("A filter cannot contain more than 50 nodes".into());
            }
            match child {
                FilterNode::Group(nested) => visit(nested, depth + 1, nodes)?,
                FilterNode::Condition(condition) => {
                    if condition.id.is_empty()
                        || condition.id.len() > 128
                        || condition.column.trim().is_empty()
                        || condition.column.len() > 256
                        || condition.operator.len() > 32
                        || condition.value.len() > 64 * 1024
                        || condition.value2.len() > 64 * 1024
                        || condition.path.len() > 512
                    {
                        return Err("Invalid or oversized filter condition".into());
                    }
                }
            }
        }
        Ok(())
    }

    if group.version != 2 {
        return Err("Unsupported saved-filter version".into());
    }
    visit(group, 0, &mut 0)
}

#[tauri::command]
pub async fn save_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
    filters: FilterGroup,
) -> Result<(), String> {
    if connection_id <= 0
        || database_name.len() > 256
        || table_name.is_empty()
        || table_name.len() > 256
    {
        return Err("Invalid filter target".to_string());
    }
    validate_filter_group(&filters)?;
    let filters_json =
        serde_json::to_string(&filters).map_err(|_| "Failed to serialize filters".to_string())?;
    if filters_json.len() > 1024 * 1024 {
        return Err("Filter configuration exceeds the 1 MiB safety limit".to_string());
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
    .map_err(|_| "Failed to save filter metadata".to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn get_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> Result<FilterGroup, String> {
    let row = sqlx::query(
        "SELECT filters_json FROM table_filters
         WHERE connection_id = ? AND database_name = ? AND table_name = ?",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&table_name)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| "Failed to load filter metadata".to_string())?;

    let Some(row) = row else {
        return Ok(FilterGroup::empty());
    };
    let group = parse_saved_filter(&row.get::<String, _>("filters_json"))?;
    validate_filter_group(&group)?;
    Ok(group)
}

#[tauri::command]
pub async fn delete_table_filters(
    state: State<'_, AppState>,
    connection_id: i64,
    database_name: String,
    table_name: String,
) -> Result<(), String> {
    sqlx::query(
        "DELETE FROM table_filters
         WHERE connection_id = ? AND database_name = ? AND table_name = ?",
    )
    .bind(connection_id)
    .bind(&database_name)
    .bind(&table_name)
    .execute(&state.db)
    .await
    .map_err(|_| "Failed to delete filter metadata".to_string())?;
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
