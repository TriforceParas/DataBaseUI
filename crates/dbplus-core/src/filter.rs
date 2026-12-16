use crate::CoreError;
use crate::CoreResult;
use serde::{Deserialize, Serialize};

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

pub fn parse_saved_filter(json: &str) -> CoreResult<FilterGroup> {
    if let Ok(group) = serde_json::from_str::<FilterGroup>(json) {
        return Ok(group);
    }
    let legacy = serde_json::from_str::<Vec<LegacyFilterCondition>>(json)
        .map_err(|_| CoreError::invalid("Saved filter data is invalid"))?;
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

pub fn validate_filter_group(group: &FilterGroup) -> CoreResult<()> {
    fn visit(group: &FilterGroup, depth: usize, nodes: &mut usize) -> CoreResult<()> {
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
