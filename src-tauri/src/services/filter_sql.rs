use crate::commands::filter::{validate_filter_group, FilterCondition, FilterGroup, FilterNode};
use crate::utils::escape_identifier;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SortState {
    pub column: String,
    pub direction: String,
}

/// Build a parameterized filter. Identifiers are quoted and values are always
/// bound separately, so renderer input can never alter query structure.
pub(crate) fn build_where_clause(
    filters: &FilterGroup,
    db_type: &str,
) -> Result<(String, Vec<String>), String> {
    validate_filter_group(filters)?;
    let mut values = Vec::new();

    fn bind(values: &mut Vec<String>, value: String, db_type: &str) -> String {
        values.push(value);
        if db_type == "postgres" {
            format!("${}", values.len())
        } else {
            "?".to_string()
        }
    }

    fn condition_sql(
        filter: &FilterCondition,
        db_type: &str,
        values: &mut Vec<String>,
    ) -> Result<String, String> {
        let column = escape_identifier(filter.column.trim(), db_type);
        if filter.operator == "is_null" {
            return Ok(format!("{column} IS NULL"));
        }
        if filter.operator == "is_not_null" {
            return Ok(format!("{column} IS NOT NULL"));
        }
        if filter.operator == "between" {
            let first = bind(values, filter.value.clone(), db_type);
            let second = bind(values, filter.value2.clone(), db_type);
            return Ok(format!("{column} BETWEEN {first} AND {second}"));
        }
        if matches!(filter.operator.as_str(), "in_list" | "not_in_list") {
            let items: Vec<String> = filter
                .value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect();
            if items.is_empty() || items.len() > 50 {
                return Err("List filters require between 1 and 50 comma-separated values".into());
            }
            let placeholders: Vec<String> = items
                .into_iter()
                .map(|value| bind(values, value, db_type))
                .collect();
            let keyword = if filter.operator == "not_in_list" {
                "NOT IN"
            } else {
                "IN"
            };
            return Ok(format!("{column} {keyword} ({})", placeholders.join(", ")));
        }
        if filter.operator == "json_path_equals" {
            let path = filter.path.trim().trim_start_matches("$.");
            if path.is_empty()
                || !path.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
                })
            {
                return Err("JSON paths may contain only names separated by dots".into());
            }
            let path_value = if db_type == "postgres" {
                path.to_string()
            } else {
                format!("$.{path}")
            };
            let path_placeholder = bind(values, path_value, db_type);
            let value_placeholder = bind(values, filter.value.clone(), db_type);
            let expression = match db_type {
                "postgres" => format!("({column} #>> string_to_array({path_placeholder}, '.'))"),
                "mysql" => format!("JSON_UNQUOTE(JSON_EXTRACT({column}, {path_placeholder}))"),
                "sqlite" => format!("json_extract({column}, {path_placeholder})"),
                _ => return Err("JSON path filters are unavailable for this database".into()),
            };
            return Ok(format!("{expression} = {value_placeholder}"));
        }

        let comparison = match filter.operator.as_str() {
            "equals" | "date_on" => "=",
            "not_equals" => "!=",
            "contains" => "LIKE",
            "not_contains" => "NOT LIKE",
            "starts_with" => "LIKE",
            "ends_with" => "LIKE",
            "greater_than" | "date_after" => ">",
            "less_than" | "date_before" => "<",
            "greater_than_or_equal" => ">=",
            "less_than_or_equal" => "<=",
            _ => return Err("Unsupported filter operator".into()),
        };
        let value = match filter.operator.as_str() {
            "contains" | "not_contains" => format!("%{}%", filter.value),
            "starts_with" => format!("{}%", filter.value),
            "ends_with" => format!("%{}", filter.value),
            _ => filter.value.clone(),
        };
        let placeholder = bind(values, value, db_type);
        Ok(format!("{column} {comparison} {placeholder}"))
    }

    fn group_sql(
        group: &FilterGroup,
        db_type: &str,
        values: &mut Vec<String>,
    ) -> Result<Option<String>, String> {
        if !group.enabled {
            return Ok(None);
        }
        let mut clauses = Vec::new();
        for child in &group.children {
            match child {
                FilterNode::Condition(condition) if condition.enabled => {
                    clauses.push(condition_sql(condition, db_type, values)?);
                }
                FilterNode::Group(nested) => {
                    if let Some(clause) = group_sql(nested, db_type, values)? {
                        clauses.push(clause);
                    }
                }
                _ => {}
            }
        }
        if clauses.is_empty() {
            return Ok(None);
        }
        let joiner = if group.combinator == "or" {
            " OR "
        } else {
            " AND "
        };
        Ok(Some(format!("({})", clauses.join(joiner))))
    }

    let clause = group_sql(filters, db_type, &mut values)?;
    Ok((
        clause
            .map(|value| format!("WHERE {value}"))
            .unwrap_or_default(),
        values,
    ))
}

pub(crate) fn build_order_by(sort: &Option<SortState>, db_type: &str) -> Result<String, String> {
    let Some(sort) = sort else {
        return Ok(String::new());
    };
    if sort.column.trim().is_empty() {
        return Ok(String::new());
    }
    let direction = match sort.direction.to_ascii_uppercase().as_str() {
        "ASC" => "ASC",
        "DESC" => "DESC",
        _ => return Err("Sort direction must be ASC or DESC".into()),
    };
    Ok(format!(
        "ORDER BY {} {}",
        escape_identifier(sort.column.trim(), db_type),
        direction
    ))
}

#[cfg(test)]
mod tests {
    use super::{build_order_by, build_where_clause, SortState};
    use crate::commands::filter::{FilterCondition, FilterGroup, FilterNode};

    #[test]
    fn filter_values_are_kept_out_of_query_structure() {
        let filters = FilterGroup {
            version: 2,
            id: "root".into(),
            enabled: true,
            combinator: "and".into(),
            children: vec![FilterNode::Condition(FilterCondition {
                id: "1".into(),
                enabled: true,
                column: "name\" OR 1=1 --".into(),
                operator: "equals".into(),
                value: "'; DROP TABLE users; --".into(),
                value2: String::new(),
                path: String::new(),
            })],
        };

        let (clause, values) = build_where_clause(&filters, "postgres").unwrap();
        assert_eq!(clause, "WHERE (\"name\"\" OR 1=1 --\" = $1)");
        assert!(!clause.contains("DROP TABLE"));
        assert_eq!(values, vec!["'; DROP TABLE users; --"]);
    }

    #[test]
    fn invalid_sort_direction_is_rejected() {
        let sort = Some(SortState {
            column: "id".into(),
            direction: "DESC; DROP TABLE users".into(),
        });
        assert!(build_order_by(&sort, "sqlite").is_err());
    }
}
