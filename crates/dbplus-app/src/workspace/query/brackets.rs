//! Bracket pairs in SQL for the editor (ED-11 colourisation and guide, ED-02 bracket match).
//!
//! Monaco's SQL tokenizer reads `[...]` and `"..."` as quoted identifiers, so only parentheses
//! are brackets; those inside strings, quoted identifiers and comments do not count.
use dbplus_core::features::engines::Engine;

/// One parenthesis outside strings and comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bracket {
    /// Byte offset of the character.
    pub offset: usize,
    pub open: bool,
    /// Nesting depth from 0 (the pair's colour is `depth % 3`); unmatched closers have none.
    pub depth: Option<usize>,
    /// Offset of the partner, when matched.
    pub partner: Option<usize>,
}

/// Every parenthesis of `text` with its depth and partner.
pub fn scan(text: &str, engine: Engine) -> Vec<Bracket> {
    let bytes = text.as_bytes();
    let mut out: Vec<Bracket> = Vec::new();
    let mut stack: Vec<usize> = Vec::new(); // indexes into `out`
    let mut i = 0;
    let quote_end = |i: usize, q: u8| -> usize {
        // Past the closing quote; a doubled quote is an escaped one.
        let mut j = i + 1;
        while j < bytes.len() {
            if bytes[j] == q {
                if bytes.get(j + 1) == Some(&q) {
                    j += 2;
                    continue;
                }
                return j + 1;
            }
            if q == b'\'' && bytes[j] == b'\\' && engine == Engine::Mysql {
                j += 2;
                continue;
            }
            j += 1;
        }
        bytes.len()
    };
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' | b'`' => i = quote_end(i, bytes[i]),
            b'[' => i = text[i..].find(']').map_or(bytes.len(), |e| i + e + 1),
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i = text[i..].find('\n').map_or(bytes.len(), |e| i + e + 1)
            }
            b'#' if engine == Engine::Mysql => {
                i = text[i..].find('\n').map_or(bytes.len(), |e| i + e + 1)
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2)
            }
            b'$' if engine == Engine::Postgres => {
                // `$tag$ ... $tag$` (a bare `$1` parameter is not a quote).
                let tag_end = text[i + 1..]
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map(|e| i + 1 + e);
                match tag_end {
                    Some(e)
                        if bytes[e] == b'$'
                            && !text[i + 1..e].starts_with(|c: char| c.is_ascii_digit()) =>
                    {
                        let tag = &text[i..=e];
                        i = text[e + 1..]
                            .find(tag)
                            .map_or(bytes.len(), |end| e + 1 + end + tag.len());
                    }
                    _ => i += 1,
                }
            }
            b'(' => {
                stack.push(out.len());
                out.push(Bracket {
                    offset: i,
                    open: true,
                    depth: Some(stack.len() - 1),
                    partner: None,
                });
                i += 1;
            }
            b')' => {
                match stack.pop() {
                    Some(open) => {
                        let depth = out[open].depth;
                        out[open].partner = Some(i);
                        out.push(Bracket {
                            offset: i,
                            open: false,
                            depth,
                            partner: Some(out[open].offset),
                        });
                    }
                    None => out.push(Bracket {
                        offset: i,
                        open: false,
                        depth: None,
                        partner: None,
                    }),
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    // Openers never closed are unmatched too.
    for open in stack {
        out[open].depth = None;
    }
    out
}

/// The bracket touching `caret` (Monaco `matchBrackets`: the one right before the caret wins,
/// then the one right after) and its partner, when it has one.
pub fn matching_pair(brackets: &[Bracket], caret: usize) -> Option<(usize, usize)> {
    let at = |offset: usize| brackets.iter().find(|b| b.offset == offset);
    let hit = caret
        .checked_sub(1)
        .and_then(at)
        .filter(|b| b.partner.is_some())
        .or_else(|| at(caret).filter(|b| b.partner.is_some()))?;
    let partner = hit.partner?;
    Some((hit.offset.min(partner), hit.offset.max(partner)))
}

/// The innermost matched pair that encloses `caret` (for the active bracket-pair guide).
pub fn enclosing_pair(brackets: &[Bracket], caret: usize) -> Option<(usize, usize, usize)> {
    brackets
        .iter()
        .filter(|b| b.open)
        .filter_map(|b| Some((b.offset, b.partner?, b.depth?)))
        .filter(|(open, close, _)| *open < caret && caret <= *close)
        .max_by_key(|(open, _, _)| *open)
}

/// Monaco's default bracket colours (`editorBracketHighlight.foreground1..3`) for the `vs-dark`
/// and `vs` base themes, and the unexpected-bracket red.
pub fn colour(depth: Option<usize>, light: bool) -> u32 {
    const DARK: [u32; 3] = [0xffd700, 0xda70d6, 0x179fff];
    const LIGHT: [u32; 3] = [0x0431fa, 0x319331, 0x7b3814];
    match depth {
        Some(d) if light => LIGHT[d % 3],
        Some(d) => DARK[d % 3],
        None => 0xff1212,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depths(text: &str, engine: Engine) -> Vec<(usize, Option<usize>)> {
        scan(text, engine)
            .iter()
            .map(|b| (b.offset, b.depth))
            .collect()
    }

    #[test]
    fn nesting_sets_depth_and_partners() {
        let text = "select (a + (b)) from t";
        let b = scan(text, Engine::Postgres);
        assert_eq!(
            depths(text, Engine::Postgres),
            vec![(7, Some(0)), (12, Some(1)), (14, Some(1)), (15, Some(0))]
        );
        assert_eq!(b[0].partner, Some(15));
        assert_eq!(b[3].partner, Some(7));
    }

    #[test]
    fn strings_identifiers_and_comments_hide_parentheses() {
        let text = "select '(', \"a(\", [x(], (1) -- (\n/* ( */ `(`";
        assert_eq!(
            depths(text, Engine::Mysql),
            vec![(24, Some(0)), (26, Some(0))]
        );
        let dollar = "select $f$ ( $f$, ($1)";
        assert_eq!(
            depths(dollar, Engine::Postgres),
            vec![(18, Some(0)), (21, Some(0))]
        );
    }

    #[test]
    fn unmatched_brackets_have_no_depth() {
        assert_eq!(depths(")(", Engine::Sqlite), vec![(0, None), (1, None)]);
    }

    #[test]
    fn the_bracket_before_the_caret_matches_first() {
        let b = scan("f(g())", Engine::Sqlite);
        assert_eq!(matching_pair(&b, 2), Some((1, 5)), "after `(`");
        assert_eq!(matching_pair(&b, 4), Some((3, 4)), "after the inner `(`");
        assert_eq!(matching_pair(&b, 6), Some((1, 5)), "after the last `)`");
        assert_eq!(matching_pair(&b, 0), None);
    }

    #[test]
    fn the_innermost_enclosing_pair_is_active() {
        let b = scan("f(a, g(b))", Engine::Sqlite);
        assert_eq!(enclosing_pair(&b, 7), Some((6, 8, 1)));
        assert_eq!(enclosing_pair(&b, 3), Some((1, 9, 0)));
        assert_eq!(enclosing_pair(&b, 0), None);
    }

    #[test]
    fn colours_cycle_by_depth() {
        assert_eq!(colour(Some(0), false), 0xffd700);
        assert_eq!(colour(Some(3), false), 0xffd700);
        assert_eq!(colour(Some(1), true), 0x319331);
        assert_eq!(colour(None, true), 0xff1212);
    }
}
