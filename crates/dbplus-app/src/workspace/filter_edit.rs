//! Editing a filter tree (the state handling of `FilterModal.tsx`), free of GPUI.

use dbplus_core::features::filter_model::empty_filter_group;
use dbplus_core::ops::filter::{FilterCondition, FilterGroup, FilterNode};

/// Groups nest at most this deep ("Group" is hidden at depth 3).
pub const MAX_DEPTH: usize = 3;

pub const OPERATORS: [(&str, &str); 19] = [
    ("equals", "Equals"),
    ("not_equals", "Does not equal"),
    ("contains", "Contains"),
    ("not_contains", "Does not contain"),
    ("starts_with", "Starts with"),
    ("ends_with", "Ends with"),
    ("greater_than", "Greater than"),
    ("less_than", "Less than"),
    ("greater_than_or_equal", "Greater than or equal"),
    ("less_than_or_equal", "Less than or equal"),
    ("is_null", "Is null"),
    ("is_not_null", "Is not null"),
    ("between", "Between"),
    ("in_list", "In list / enum values"),
    ("not_in_list", "Not in list / enum values"),
    ("date_on", "Date is"),
    ("date_before", "Date before"),
    ("date_after", "Date after"),
    ("json_path_equals", "JSON path equals"),
];

pub fn new_condition(column: &str) -> FilterNode {
    FilterNode::Condition(FilterCondition {
        id: uuid::Uuid::new_v4().to_string(),
        enabled: true,
        column: column.to_string(),
        operator: "contains".into(),
        value: String::new(),
        value2: String::new(),
        path: String::new(),
    })
}

/// The tree the modal starts from: the saved filter, or one blank condition.
pub fn initial(saved: &FilterGroup, first_column: &str) -> FilterGroup {
    if saved.children.is_empty() {
        FilterGroup {
            children: vec![new_condition(first_column)],
            ..empty_filter_group()
        }
    } else {
        saved.clone()
    }
}

pub fn update_condition(
    group: &mut FilterGroup,
    id: &str,
    change: &mut impl FnMut(&mut FilterCondition),
) -> bool {
    for node in &mut group.children {
        match node {
            FilterNode::Condition(c) if c.id == id => {
                change(c);
                return true;
            }
            FilterNode::Group(g) => {
                if update_condition(g, id, change) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub fn update_group(
    group: &mut FilterGroup,
    id: &str,
    change: &mut impl FnMut(&mut FilterGroup),
) -> bool {
    if group.id == id {
        change(group);
        return true;
    }
    group.children.iter_mut().any(|node| match node {
        FilterNode::Group(g) => update_group(g, id, change),
        _ => false,
    })
}

/// Removes a condition or nested group by id.
pub fn remove_node(group: &mut FilterGroup, id: &str) -> bool {
    let before = group.children.len();
    group.children.retain(|node| match node {
        FilterNode::Condition(c) => c.id != id,
        FilterNode::Group(g) => g.id != id,
    });
    if group.children.len() != before {
        return true;
    }
    group.children.iter_mut().any(|node| match node {
        FilterNode::Group(g) => remove_node(g, id),
        _ => false,
    })
}

/// Depth of the group with `id` (the root is 0).
pub fn depth_of(group: &FilterGroup, id: &str, depth: usize) -> Option<usize> {
    if group.id == id {
        return Some(depth);
    }
    group.children.iter().find_map(|node| match node {
        FilterNode::Group(g) => depth_of(g, id, depth + 1),
        _ => None,
    })
}

pub fn add_condition(group: &mut FilterGroup, group_id: &str, column: &str) {
    update_group(group, group_id, &mut |g| {
        g.children.push(new_condition(column))
    });
}

/// Adds an empty nested group, unless it would nest deeper than [`MAX_DEPTH`].
pub fn add_group(group: &mut FilterGroup, group_id: &str) -> bool {
    match depth_of(group, group_id, 0) {
        Some(depth) if depth < MAX_DEPTH => update_group(group, group_id, &mut |g| {
            g.children.push(FilterNode::Group(empty_filter_group()))
        }),
        _ => false,
    }
}

/// Which value fields a condition shows: (path, value, upper value).
pub fn fields(operator: &str) -> (bool, bool, bool) {
    (
        operator == "json_path_equals",
        !matches!(operator, "is_null" | "is_not_null" | "between"),
        operator == "between",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(group: &FilterGroup) -> Vec<String> {
        group
            .children
            .iter()
            .map(|n| match n {
                FilterNode::Condition(c) => c.id.clone(),
                FilterNode::Group(g) => g.id.clone(),
            })
            .collect()
    }

    #[test]
    fn a_blank_filter_starts_with_one_condition() {
        let g = initial(&empty_filter_group(), "id");
        assert_eq!(g.children.len(), 1);
        let saved = FilterGroup {
            children: vec![new_condition("a"), new_condition("b")],
            ..empty_filter_group()
        };
        assert_eq!(initial(&saved, "id").children.len(), 2);
    }

    #[test]
    fn conditions_and_groups_are_edited_by_id_at_any_depth() {
        let mut root = empty_filter_group();
        let root_id = root.id.clone();
        assert!(add_group(&mut root, &root_id));
        let nested = ids(&root)[0].clone();
        add_condition(&mut root, &nested, "name");
        let FilterNode::Group(inner) = &root.children[0] else {
            panic!()
        };
        let cond = ids(inner)[0].clone();
        assert!(update_condition(&mut root, &cond, &mut |c| {
            c.operator = "between".into();
            c.value = "1".into();
        }));
        assert!(update_group(&mut root, &nested, &mut |g| g.combinator = "or".into()));
        assert!(remove_node(&mut root, &cond));
        assert!(!remove_node(&mut root, &cond));
        assert!(remove_node(&mut root, &nested));
        assert!(root.children.is_empty());
    }

    #[test]
    fn nesting_stops_at_the_depth_limit() {
        let mut root = empty_filter_group();
        let mut target = root.id.clone();
        for _ in 0..MAX_DEPTH {
            assert!(add_group(&mut root, &target));
            target = last_group_id(&root);
        }
        assert!(
            !add_group(&mut root, &target),
            "depth 3 cannot hold another group"
        );
    }

    fn last_group_id(group: &FilterGroup) -> String {
        match group.children.last() {
            Some(FilterNode::Group(g)) => last_group_id(g),
            _ => group.id.clone(),
        }
    }

    #[test]
    fn operators_decide_which_fields_show() {
        assert_eq!(fields("contains"), (false, true, false));
        assert_eq!(fields("is_null"), (false, false, false));
        assert_eq!(fields("between"), (false, false, true));
        assert_eq!(fields("json_path_equals"), (true, true, false));
    }
}
