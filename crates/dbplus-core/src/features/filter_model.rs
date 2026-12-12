//! Filter helpers shown in the toolbar (port of `features/filters/filterModel.ts`).

use crate::filter::{FilterGroup, FilterNode};

pub fn empty_filter_group() -> FilterGroup {
    FilterGroup {
        version: 2,
        id: uuid::Uuid::new_v4().to_string(),
        enabled: true,
        combinator: "and".into(),
        children: Vec::new(),
    }
}

/// How many conditions will actually apply (enabled, with a column, inside enabled groups).
pub fn count_enabled_conditions(group: &FilterGroup) -> usize {
    if !group.enabled {
        return 0;
    }
    group
        .children
        .iter()
        .map(|node| match node {
            FilterNode::Condition(item) => usize::from(item.enabled && !item.column.is_empty()),
            FilterNode::Group(inner) => count_enabled_conditions(inner),
        })
        .sum()
}

/// A human-readable predicate with numbered placeholders, for the filter popover footer.
pub fn filter_predicate_preview(group: &FilterGroup) -> String {
    fn render(group: &FilterGroup, parameter: &mut usize) -> String {
        if !group.enabled {
            return String::new();
        }
        let next = |parameter: &mut usize| {
            *parameter += 1;
            format!("${parameter}")
        };
        let mut clauses = Vec::new();
        for node in &group.children {
            let clause = match node {
                FilterNode::Group(inner) => render(inner, parameter),
                FilterNode::Condition(item) => {
                    if !item.enabled || item.column.is_empty() {
                        String::new()
                    } else {
                        let column = format!("«{}»", item.column);
                        match item.operator.as_str() {
                            "is_null" => format!("{column} IS NULL"),
                            "is_not_null" => format!("{column} IS NOT NULL"),
                            "between" => {
                                let (a, b) = (next(parameter), next(parameter));
                                format!("{column} BETWEEN {a} AND {b}")
                            }
                            "in_list" | "not_in_list" => {
                                let size = item
                                    .value
                                    .split(',')
                                    .filter(|s| !s.is_empty())
                                    .count()
                                    .max(1);
                                let operator = if item.operator == "not_in_list" {
                                    "NOT IN"
                                } else {
                                    "IN"
                                };
                                let marks: Vec<String> =
                                    (0..size).map(|_| next(parameter)).collect();
                                format!("{column} {operator} ({})", marks.join(", "))
                            }
                            "json_path_equals" => {
                                let (a, b) = (next(parameter), next(parameter));
                                format!("JSON_PATH({column}, {a}) = {b}")
                            }
                            other => format!(
                                "{column} {} {}",
                                other.replace('_', " ").to_uppercase(),
                                next(parameter)
                            ),
                        }
                    }
                }
            };
            if !clause.is_empty() {
                clauses.push(clause);
            }
        }
        let joiner = if group.combinator == "or" {
            " OR "
        } else {
            " AND "
        };
        if clauses.is_empty() {
            String::new()
        } else {
            format!("({})", clauses.join(joiner))
        }
    }
    let mut parameter = 0;
    let text = render(group, &mut parameter);
    if text.is_empty() {
        "(no active predicate)".to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::{count_enabled_conditions, empty_filter_group, filter_predicate_preview};
    use crate::filter::{FilterCondition, FilterGroup, FilterNode};

    fn cond(column: &str, operator: &str, value: &str) -> FilterNode {
        FilterNode::Condition(FilterCondition {
            id: "c".into(),
            enabled: true,
            column: column.into(),
            operator: operator.into(),
            value: value.into(),
            value2: String::new(),
            path: String::new(),
        })
    }

    fn group(combinator: &str, children: Vec<FilterNode>) -> FilterGroup {
        FilterGroup {
            combinator: combinator.into(),
            children,
            ..empty_filter_group()
        }
    }

    #[test]
    fn empty_group_has_no_predicate() {
        let g = empty_filter_group();
        assert_eq!(g.version, 2);
        assert_eq!(count_enabled_conditions(&g), 0);
        assert_eq!(filter_predicate_preview(&g), "(no active predicate)");
    }

    #[test]
    fn placeholders_are_numbered_across_operators() {
        let g = group(
            "and",
            vec![
                cond("age", "between", ""),
                cond("id", "in_list", "1,2,3"),
                cond("name", "like", "x"),
                cond("note", "is_null", ""),
                cond("doc", "json_path_equals", ""),
            ],
        );
        assert_eq!(
            filter_predicate_preview(&g),
            "(«age» BETWEEN $1 AND $2 AND «id» IN ($3, $4, $5) AND «name» LIKE $6 AND «note» IS NULL AND JSON_PATH(«doc», $7) = $8)"
        );
        assert_eq!(count_enabled_conditions(&g), 5);
    }

    #[test]
    fn nested_groups_disabled_items_and_or() {
        let mut off = cond("skip", "like", "x");
        if let FilterNode::Condition(c) = &mut off {
            c.enabled = false;
        }
        let inner = group(
            "or",
            vec![
                cond("a", "equals", "1"),
                cond("b", "not_in_list", ""),
                off,
                cond("", "like", ""),
            ],
        );
        let outer = group(
            "and",
            vec![cond("z", "greater_than", "0"), FilterNode::Group(inner)],
        );
        assert_eq!(
            filter_predicate_preview(&outer),
            "(«z» GREATER THAN $1 AND («a» EQUALS $2 OR «b» NOT IN ($3)))"
        );
        assert_eq!(count_enabled_conditions(&outer), 3);
        let mut disabled = outer.clone();
        disabled.enabled = false;
        assert_eq!(count_enabled_conditions(&disabled), 0);
        assert_eq!(filter_predicate_preview(&disabled), "(no active predicate)");
    }
}
