//! The schema diagram's graph (port of `calculateNodesAndEdges` in `SchemaVisualizer.tsx`): which
//! tables relate, which rows each card shows, the left-to-right layered layout that stands in for
//! dagre, and the PCB-style route of every relationship line. No UI.

use std::collections::{BTreeMap, HashMap, HashSet};

use dbplus_core::features::relationship_colors::{
    build_referenced_key_color_map, locale_compare, stable_string_hash,
};
use dbplus_core::models::ColumnSchema;

pub const NODE_WIDTH: f32 = 240.0;
pub const HEADER_HEIGHT: f32 = 44.0;
pub const ROW_HEIGHT: f32 = 28.0;
pub const TOGGLE_HEIGHT: f32 = 27.0;
const NODE_SEPARATION: f32 = 55.0;
const RANK_SEPARATION: f32 = 145.0;
const MARGIN: f32 = 45.0;
const FALLBACK_COLOR: &str = "#64748b";

#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    pub source_table: String,
    pub source_column: String,
    pub target_table: String,
    pub target_column: String,
    pub referenced_key: String,
    pub key: String,
    pub color: String,
}

/// Every foreign key whose target table is in the diagram, sorted by key, with its colour.
pub fn relationships(
    tables: &[String],
    schemas: &HashMap<String, Vec<ColumnSchema>>,
) -> Vec<Relationship> {
    let mut found = Vec::new();
    for table in tables {
        for column in schemas.get(table).into_iter().flatten() {
            let Some(fk) = &column.foreign_key else {
                continue;
            };
            let Some(target) = tables
                .iter()
                .find(|c| c.to_lowercase() == fk.referenced_table.to_lowercase())
            else {
                continue;
            };
            found.push(Relationship {
                source_table: table.clone(),
                source_column: column.name.clone(),
                target_table: target.clone(),
                target_column: fk.referenced_column.clone(),
                referenced_key: format!(
                    "{}.{}",
                    target.to_lowercase(),
                    fk.referenced_column.to_lowercase()
                ),
                key: format!(
                    "{}.{}->{}.{}",
                    table.to_lowercase(),
                    column.name.to_lowercase(),
                    target.to_lowercase(),
                    fk.referenced_column.to_lowercase()
                ),
                color: String::new(),
            });
        }
    }
    let colors = build_referenced_key_color_map(found.iter().map(|r| r.referenced_key.clone()));
    for relationship in &mut found {
        relationship.color = colors
            .get(&relationship.referenced_key)
            .cloned()
            .unwrap_or_else(|| FALLBACK_COLOR.into());
    }
    found.sort_by(|a, b| locale_compare(&a.key, &b.key));
    found
}

/// Columns of each table that something references (shown even when the card is collapsed).
pub fn connected_columns(relationships: &[Relationship]) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for r in relationships {
        let list = out.entry(r.target_table.clone()).or_default();
        if !list.contains(&r.target_column) {
            list.push(r.target_column.clone());
        }
    }
    out
}

/// Colour of every referenced column, per table (lower-cased column name).
pub fn referenced_colors(
    relationships: &[Relationship],
) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    for r in relationships {
        out.entry(r.target_table.clone())
            .or_default()
            .insert(r.target_column.to_lowercase(), r.color.clone());
    }
    out
}

/// Indices of the columns a card lists: primary keys, foreign keys, referenced columns, then
/// (when expanded) the rest. Also how many are hidden.
pub fn visible_columns(
    columns: &[ColumnSchema],
    expanded: bool,
    connected: &[String],
) -> (Vec<usize>, usize) {
    let connected: HashSet<String> = connected.iter().map(|c| c.to_lowercase()).collect();
    let (mut pks, mut fks, mut ends, mut others) = (vec![], vec![], vec![], vec![]);
    for (i, c) in columns.iter().enumerate() {
        if c.is_primary_key {
            pks.push(i);
        } else if c.foreign_key.is_some() {
            fks.push(i);
        } else if connected.contains(&c.name.to_lowercase()) {
            ends.push(i);
        } else {
            others.push(i);
        }
    }
    let hidden = if expanded { 0 } else { others.len() };
    let mut shown = [pks, fks, ends].concat();
    if expanded {
        shown.extend(others);
    }
    (shown, hidden)
}

/// Height of a card with `rows` visible rows and a "more columns" toggle when `toggle`.
pub fn card_height(rows: usize, toggle: bool) -> f32 {
    HEADER_HEIGHT + rows as f32 * ROW_HEIGHT + if toggle { TOGGLE_HEIGHT } else { 0.0 }
}

/// Collapsed height used by the layout (`Math.max(nodeHeight, 72)`).
pub fn layout_height(columns: &[ColumnSchema], connected: &[String]) -> f32 {
    let (rows, _) = visible_columns(columns, false, connected);
    card_height(rows.len(), columns.len() > rows.len()).max(72.0)
}

/// Top-left positions from a left-to-right layered layout: ranks follow the relationships
/// (cycles are cut), rows are ordered to keep lines short, and every rank is stacked and
/// centred on its neighbours.
pub fn layout(nodes: &[(String, f32)], edges: &[(String, String)]) -> HashMap<String, (f32, f32)> {
    let n = nodes.len();
    let index: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (a, b) in edges {
        if let (Some(&a), Some(&b)) = (index.get(a.as_str()), index.get(b.as_str())) {
            if a != b && !out_edges[a].contains(&b) {
                out_edges[a].push(b);
            }
        }
    }

    // Cut cycles: keep only edges that point forward in a depth-first order.
    let mut state = vec![0u8; n];
    let mut forward: Vec<Vec<usize>> = vec![Vec::new(); n];
    fn visit(v: usize, out: &[Vec<usize>], state: &mut [u8], forward: &mut [Vec<usize>]) {
        state[v] = 1;
        for &w in &out[v] {
            match state[w] {
                0 => {
                    forward[v].push(w);
                    visit(w, out, state, forward);
                }
                2 => forward[v].push(w),
                _ => {} // back edge: dropped
            }
        }
        state[v] = 2;
    }
    for v in 0..n {
        if state[v] == 0 {
            visit(v, &out_edges, &mut state, &mut forward);
        }
    }

    // Longest-path ranks.
    let mut rank = vec![0usize; n];
    let mut indegree = vec![0usize; n];
    for targets in &forward {
        for &w in targets {
            indegree[w] += 1;
        }
    }
    let mut queue: Vec<usize> = (0..n).filter(|&v| indegree[v] == 0).collect();
    let mut head = 0;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        for &w in &forward[v] {
            rank[w] = rank[w].max(rank[v] + 1);
            indegree[w] -= 1;
            if indegree[w] == 0 {
                queue.push(w);
            }
        }
    }
    let ranks = rank.iter().copied().max().map_or(0, |m| m + 1);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); ranks];
    for v in 0..n {
        layers[rank[v]].push(v);
    }

    // Neighbours in the adjacent ranks (any direction).
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); n];
    for v in 0..n {
        for &w in &forward[v] {
            down[v].push(w);
            up[w].push(v);
        }
    }

    // Order each layer by the mean position of its neighbours, sweeping both ways.
    let mut position = vec![0f32; n];
    let place = |layers: &[Vec<usize>], position: &mut [f32]| {
        for layer in layers {
            for (i, &v) in layer.iter().enumerate() {
                position[v] = i as f32;
            }
        }
    };
    place(&layers, &mut position);
    for sweep in 0..8 {
        let downward = sweep % 2 == 0;
        let order: Vec<usize> = if downward {
            (1..ranks).collect()
        } else {
            (0..ranks.saturating_sub(1)).rev().collect()
        };
        for r in order {
            let neighbours = if downward { &up } else { &down };
            let mut keyed: Vec<(f32, usize, usize)> = layers[r]
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let list = &neighbours[v];
                    let key = if list.is_empty() {
                        position[v]
                    } else {
                        list.iter().map(|&w| position[w]).sum::<f32>() / list.len() as f32
                    };
                    (key, i, v)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            layers[r] = keyed.into_iter().map(|(_, _, v)| v).collect();
            for (i, &v) in layers[r].iter().enumerate() {
                position[v] = i as f32;
            }
        }
    }

    // Vertical coordinates: stack, then pull each node towards its neighbours' centres without
    // overlapping, a few passes in both directions.
    let mut y = vec![0f32; n];
    for layer in &layers {
        let mut cursor = 0.0;
        for &v in layer {
            y[v] = cursor;
            cursor += nodes[v].1 + NODE_SEPARATION;
        }
    }
    let centre = |y: &[f32], v: usize| y[v] + nodes[v].1 / 2.0;
    for pass in 0..6 {
        let downward = pass % 2 == 0;
        let order: Vec<usize> = if downward {
            (0..ranks).collect()
        } else {
            (0..ranks).rev().collect()
        };
        for r in order {
            let neighbours = if downward { &up } else { &down };
            let layer = layers[r].clone();
            let mut wanted: Vec<f32> = layer
                .iter()
                .map(|&v| {
                    let list = &neighbours[v];
                    if list.is_empty() {
                        centre(&y, v)
                    } else {
                        list.iter().map(|&w| centre(&y, w)).sum::<f32>() / list.len() as f32
                    }
                })
                .collect();
            // Left to right: never above the previous node plus separation.
            let mut floor = f32::MIN;
            for (i, &v) in layer.iter().enumerate() {
                let top = (wanted[i] - nodes[v].1 / 2.0).max(floor);
                wanted[i] = top;
                floor = top + nodes[v].1 + NODE_SEPARATION;
            }
            for (i, &v) in layer.iter().enumerate() {
                y[v] = wanted[i];
            }
        }
    }
    let top = y.iter().copied().fold(f32::MAX, f32::min);
    let top = if top == f32::MAX { 0.0 } else { top };

    let mut out = HashMap::new();
    for v in 0..n {
        let x = MARGIN + rank[v] as f32 * (NODE_WIDTH + RANK_SEPARATION);
        out.insert(nodes[v].0.clone(), (x, y[v] - top + MARGIN));
    }
    out
}

/// The lane offset of a relationship's vertical trunk, spread over 36..108 by a stable hash.
pub fn lane(key: &str) -> f32 {
    36.0 + (stable_string_hash(key) % 7201) as f32 / 100.0
}

/// The corner points of a relationship line from `(sx, sy)` to `(tx, ty)` (`CircuitEdge`).
pub fn route(sx: f32, sy: f32, tx: f32, ty: f32, trunk_offset: f32) -> Vec<(f32, f32)> {
    let direction = if tx >= sx { 1.0 } else { -1.0 };
    let horizontal = (tx - sx).abs();
    let corner = (horizontal / 8.0).clamp(8.0, 18.0);
    let max_trunk = (corner + 4.0).max(horizontal - corner * 2.0);
    let min_trunk = 28.0f32.min(max_trunk);
    let ratio = ((trunk_offset - 36.0) / 72.01).clamp(0.0, 1.0);
    let trunk = min_trunk + (max_trunk - min_trunk) * ratio;
    let trunk_x = tx - direction * trunk;
    let vertical = (ty - sy).abs();
    let vdir = if ty >= sy { 1.0 } else { -1.0 };
    let source_len = (trunk_x - sx).abs();
    let target_len = (tx - trunk_x).abs();
    let lead = 16.0f32.min(horizontal / 5.0);
    let chamfer = corner
        .min(vertical / 2.0)
        .min(source_len / 2.0)
        .min(target_len / 2.0);
    vec![
        (sx, sy),
        (sx + direction * lead, sy),
        (trunk_x - direction * chamfer, sy),
        (trunk_x, sy + vdir * chamfer),
        (trunk_x, ty - vdir * chamfer),
        (trunk_x + direction * chamfer, ty),
        (tx - direction * lead, ty),
        (tx, ty),
    ]
}

/// A table's columns by name, for the card and the line endpoints.
pub type Schemas = BTreeMap<String, Vec<ColumnSchema>>;

#[cfg(test)]
mod tests {
    use super::*;
    use dbplus_core::models::ForeignKey;

    fn col(name: &str, pk: bool, fk: Option<(&str, &str)>) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            type_name: "INT".into(),
            is_nullable: true,
            is_primary_key: pk,
            is_auto_increment: false,
            is_unique: false,
            default_value: None,
            foreign_key: fk.map(|(t, c)| ForeignKey {
                referenced_table: t.into(),
                referenced_column: c.into(),
            }),
        }
    }

    fn shop() -> (Vec<String>, HashMap<String, Vec<ColumnSchema>>) {
        let tables: Vec<String> = ["orders", "users", "items"].map(String::from).to_vec();
        let mut s = HashMap::new();
        s.insert(
            "users".into(),
            vec![col("id", true, None), col("bio", false, None)],
        );
        s.insert(
            "orders".into(),
            vec![
                col("id", true, None),
                col("user_id", false, Some(("Users", "id"))),
                col("note", false, None),
            ],
        );
        s.insert(
            "items".into(),
            vec![
                col("id", true, None),
                col("order_id", false, Some(("orders", "id"))),
            ],
        );
        (tables, s)
    }

    #[test]
    fn relationships_match_case_insensitively_and_share_a_colour_per_target() {
        let (tables, schemas) = shop();
        let rels = relationships(&tables, &schemas);
        assert_eq!(rels.len(), 2);
        assert_eq!(rels[0].key, "items.order_id->orders.id");
        assert_eq!(rels[1].target_table, "users");
        assert_ne!(rels[0].color, rels[1].color);
        let connected = connected_columns(&rels);
        assert_eq!(connected["users"], vec!["id"]);
        assert_eq!(referenced_colors(&rels)["orders"]["id"], rels[0].color);
    }

    #[test]
    fn cards_list_keys_and_referenced_columns_until_expanded() {
        let (_, schemas) = shop();
        let orders = &schemas["orders"];
        let (shown, hidden) = visible_columns(orders, false, &[]);
        assert_eq!(shown, vec![0, 1]);
        assert_eq!(hidden, 1);
        let (shown, hidden) = visible_columns(orders, true, &[]);
        assert_eq!((shown, hidden), (vec![0, 1, 2], 0));
        let (shown, _) = visible_columns(orders, false, &["NOTE".to_string()]);
        assert_eq!(shown, vec![0, 1, 2]);
        assert_eq!(layout_height(orders, &[]), 44.0 + 2.0 * 28.0 + 27.0);
        assert_eq!(layout_height(&[col("a", true, None)], &[]), 72.0);
    }

    #[test]
    fn layout_ranks_follow_relationships_and_nodes_do_not_overlap() {
        let nodes: Vec<(String, f32)> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| (n.to_string(), 100.0))
            .collect();
        let edges = vec![
            ("a".to_string(), "b".to_string()),
            ("a".to_string(), "c".to_string()),
            ("b".to_string(), "d".to_string()),
            ("c".to_string(), "d".to_string()),
        ];
        let pos = layout(&nodes, &edges);
        assert!(pos["a"].0 < pos["b"].0 && pos["b"].0 < pos["d"].0);
        assert_eq!(pos["b"].0, pos["c"].0);
        let (b, c) = (pos["b"].1, pos["c"].1);
        assert!((b - c).abs() >= 100.0 + NODE_SEPARATION - 0.01, "{b} {c}");
        assert!(pos.values().all(|(x, y)| *x >= MARGIN && *y >= MARGIN));
        assert_eq!(layout(&nodes, &edges), pos, "deterministic");
    }

    #[test]
    fn cycles_and_loners_still_get_a_place() {
        let nodes: Vec<(String, f32)> = ["a", "b", "x"]
            .iter()
            .map(|n| (n.to_string(), 80.0))
            .collect();
        let edges = vec![
            ("a".to_string(), "b".to_string()),
            ("b".to_string(), "a".to_string()),
            ("a".to_string(), "a".to_string()),
        ];
        let pos = layout(&nodes, &edges);
        assert_eq!(pos.len(), 3);
        assert!(layout(&[], &[]).is_empty());
    }

    #[test]
    fn routes_leave_and_arrive_horizontally_through_one_vertical_trunk() {
        let pts = route(0.0, 0.0, 400.0, 200.0, lane("k"));
        assert_eq!(pts.first(), Some(&(0.0, 0.0)));
        assert_eq!(pts.last(), Some(&(400.0, 200.0)));
        assert_eq!(pts[3].0, pts[4].0, "the trunk is vertical");
        assert!(pts
            .windows(2)
            .all(|w| (w[0].0 - w[1].0).abs() > 0.0 || (w[0].1 - w[1].1).abs() > 0.0));
        let back = route(400.0, 0.0, 0.0, 0.0, 72.0);
        assert!(back[1].0 < 400.0, "backward lines leave to the left");
        assert!((36.0..=108.01).contains(&lane("anything")));
    }
}
