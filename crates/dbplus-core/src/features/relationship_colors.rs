//! Stable colours for foreign-key relationships in the schema diagram
//! (port of `features/schema/relationshipColors.ts`). All foreign keys that reference the same
//! `table.column` share one colour; different targets stay distinct.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

pub const RELATIONSHIP_PALETTE: [&str; 18] = [
    "#2563eb", "#dc2626", "#059669", "#d97706", "#7c3aed", "#db2777", "#0891b2", "#65a30d",
    "#ea580c", "#4f46e5", "#0d9488", "#c026d3", "#b91c1c", "#0284c7", "#9333ea", "#15803d",
    "#ca8a04", "#e11d48",
];

/// FNV-1a over UTF-16 code units, matching `charCodeAt` in the React version.
pub fn stable_string_hash(value: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn overflow_color(index: usize) -> String {
    let overflow = (index - RELATIONSHIP_PALETTE.len()) as f64;
    let hue = ((overflow * 137.508 + 24.0) % 360.0).round() as i64;
    let lightness = 42 + ((overflow / 360.0).floor() as i64 % 3) * 8;
    format!("hsl({hue} 72% {lightness}%)")
}

/// Primary-level ordering of ASCII characters under the CLDR root collation, which is what
/// `String.prototype.localeCompare` uses in the webview: punctuation < digits < letters, and the
/// punctuation itself in CLDR order (`_` sorts before `.`, unlike byte order).
fn collation_rank(c: char) -> (u8, u32) {
    const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if c.is_whitespace() {
        (0, u32::from(c))
    } else if let Some(position) = PUNCTUATION.find(c) {
        (1, position as u32)
    } else if c.is_ascii_digit() {
        (2, u32::from(c))
    } else if c.is_alphabetic() {
        (3, c.to_lowercase().next().map_or(0, u32::from))
    } else {
        (4, u32::from(c))
    }
}

pub fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(collation_rank)
        .cmp(right.chars().map(collation_rank))
}

/// One colour (CSS string) per lower-cased referenced key.
pub fn build_referenced_key_color_map<I, S>(referenced_keys: I) -> BTreeMap<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut keys: Vec<String> = referenced_keys
        .into_iter()
        .map(|key| key.as_ref().to_lowercase())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    keys.sort_by(|a, b| locale_compare(a, b));

    let mut available: HashSet<usize> = (0..RELATIONSHIP_PALETTE.len()).collect();
    let mut colors = BTreeMap::new();
    for (index, key) in keys.into_iter().enumerate() {
        if available.is_empty() {
            colors.insert(key, overflow_color(index));
            continue;
        }
        let base = stable_string_hash(&key) as usize % RELATIONSHIP_PALETTE.len();
        let mut selected = base;
        for attempt in 0..RELATIONSHIP_PALETTE.len() {
            let candidate = (base + attempt * 7) % RELATIONSHIP_PALETTE.len();
            if available.contains(&candidate) {
                selected = candidate;
                break;
            }
        }
        available.remove(&selected);
        colors.insert(key, RELATIONSHIP_PALETTE[selected].to_string());
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::{
        build_referenced_key_color_map, locale_compare, stable_string_hash, RELATIONSHIP_PALETTE,
    };
    use std::cmp::Ordering;
    use std::collections::HashSet;

    #[test]
    fn hash_matches_known_fnv1a_values() {
        assert_eq!(stable_string_hash(""), 0x811c_9dc5);
        assert_eq!(stable_string_hash("a"), 0xe40c_292c);
        assert_eq!(stable_string_hash("foobar"), 0xbf9c_f968);
    }

    #[test]
    fn same_key_same_colour_distinct_keys_distinct_colours() {
        let colors =
            build_referenced_key_color_map(["Users.ID", "users.id", "orders.id", "items.id"]);
        assert_eq!(colors.len(), 3, "case-insensitive de-duplication");
        let distinct: HashSet<_> = colors.values().collect();
        assert_eq!(distinct.len(), 3);
        assert!(colors
            .values()
            .all(|c| RELATIONSHIP_PALETTE.contains(&c.as_str())));
    }

    #[test]
    fn assignment_is_independent_of_input_order() {
        let a = build_referenced_key_color_map(["a.x", "b.y", "c.z", "d.w"]);
        let b = build_referenced_key_color_map(["d.w", "c.z", "b.y", "a.x"]);
        assert_eq!(a, b);
    }

    #[test]
    fn overflow_keys_get_generated_hsl_colours() {
        let keys: Vec<String> = (0..20).map(|n| format!("t{n:02}.id")).collect();
        let colors = build_referenced_key_color_map(&keys);
        assert_eq!(colors.len(), 20);
        let generated = colors.values().filter(|c| c.starts_with("hsl(")).count();
        assert_eq!(generated, 2);
        let distinct: HashSet<_> = colors.values().collect();
        assert_eq!(distinct.len(), 20);
    }

    #[test]
    fn locale_compare_puts_underscore_before_dot_and_digits_before_letters() {
        assert_eq!(locale_compare("users_log.id", "users.id"), Ordering::Less);
        assert_eq!(locale_compare("t1.id", "ta.id"), Ordering::Less);
        assert_eq!(locale_compare("_x", "1x"), Ordering::Less);
        assert_eq!(locale_compare("a", "ab"), Ordering::Less);
        assert_eq!(locale_compare("same", "same"), Ordering::Equal);
    }
}
