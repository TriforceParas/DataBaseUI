//! ED-16 editing commands Monaco has by default and the editor component does not: add the next
//! occurrence (Ctrl+D), select all occurrences (Ctrl+Shift+L), toggle line comment (Ctrl+/), move
//! lines (Alt+Up/Down), copy lines, delete lines (Ctrl+Shift+K).
//!
//! Each line command returns one [`Edit`]: a byte range of whole lines, its replacement and the
//! selections afterwards, so the view applies it as a single undoable change.

use std::ops::Range;

/// A replacement of `range` by `text`, with the selections to set afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selections: Vec<Range<usize>>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word touching `offset`, if any.
pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = offset
        + text[offset..]
            .char_indices()
            .find(|(_, c)| !is_word(*c))
            .map_or(text.len() - offset, |(i, _)| i);
    (start < end).then_some(start..end)
}

fn whole_word(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

fn matches<'a>(
    text: &'a str,
    needle: &'a str,
    words_only: bool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(needle)
        .map(|(i, m)| i..i + m.len())
        .filter(move |r| !words_only || whole_word(text, r))
}

/// Ctrl+D (`addSelectionToNextFindMatch`). `selections` are in the order they were made, the
/// newest last. With one empty selection, the word at the caret is selected (later matches are
/// then whole words only); otherwise the next match of the newest selection's text after it is
/// added, wrapping around, skipping matches already selected. `None` when nothing changes.
pub fn add_next_occurrence(
    text: &str,
    selections: &[Range<usize>],
    words_only: bool,
) -> Option<(Vec<Range<usize>>, bool)> {
    let newest = selections.last()?.clone();
    if newest.is_empty() {
        let word = word_at(text, newest.start)?;
        let mut out = selections[..selections.len() - 1].to_vec();
        out.push(word);
        return Some((out, true));
    }
    let needle = &text[newest.clone()];
    let taken = |r: &Range<usize>| {
        selections
            .iter()
            .any(|s| s.start < r.end && r.start < s.end)
    };
    let found = matches(text, needle, words_only)
        .find(|r| r.start >= newest.end && !taken(r))
        .or_else(|| matches(text, needle, words_only).find(|r| !taken(r)))?;
    let mut out = selections.to_vec();
    out.push(found);
    Some((out, words_only))
}

/// Ctrl+Shift+L (`selectHighlights`): every match of the selection (or of the word at the caret,
/// whole words only), with the one at the selection kept primary (first).
pub fn all_occurrences(text: &str, selection: &Range<usize>) -> Option<Vec<Range<usize>>> {
    let (needle_range, words_only) = if selection.is_empty() {
        (word_at(text, selection.start)?, true)
    } else {
        (selection.clone(), false)
    };
    let needle = &text[needle_range.clone()];
    let mut out = vec![needle_range.clone()];
    out.extend(matches(text, needle, words_only).filter(|r| *r != needle_range));
    Some(out)
}

/// Start offsets of each line.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

fn line_of(starts: &[usize], offset: usize) -> usize {
    starts.partition_point(|&s| s <= offset) - 1
}

/// The lines the selections cover (a selection ending at the start of a line does not cover it,
/// as in Monaco), as a sorted, deduplicated list.
fn covered_lines(starts: &[usize], selections: &[Range<usize>]) -> Vec<usize> {
    let mut lines: Vec<usize> = selections
        .iter()
        .flat_map(|s| {
            let first = line_of(starts, s.start);
            let mut last = line_of(starts, s.end);
            if last > first && starts[last] == s.end {
                last -= 1;
            }
            first..=last
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// The byte range of lines `first..=last`, without the final newline.
fn lines_range(text: &str, starts: &[usize], first: usize, last: usize) -> Range<usize> {
    let end = starts.get(last + 1).map_or(text.len(), |s| s - 1);
    starts[first]..end
}

/// Ctrl+/ (`commentLine`) with SQL's `-- `: comments the covered lines at their smallest
/// indentation, or uncomments them when every non-blank one is already a comment.
pub fn toggle_comment(text: &str, selections: &[Range<usize>]) -> Edit {
    let starts = line_starts(text);
    let lines = covered_lines(&starts, selections);
    let (first, last) = (lines[0], *lines.last().expect("one line"));
    let range = lines_range(text, &starts, first, last);
    let line_text = |l: usize| &text[lines_range(text, &starts, l, l)];
    let indent = |s: &str| s.len() - s.trim_start().len();
    let non_blank: Vec<usize> = lines
        .iter()
        .copied()
        .filter(|l| !line_text(*l).trim().is_empty())
        .collect();
    let targets = if non_blank.is_empty() {
        lines.clone()
    } else {
        non_blank
    };
    let uncomment = !targets.is_empty()
        && targets
            .iter()
            .all(|l| line_text(*l).trim_start().starts_with("--"));
    let column = targets
        .iter()
        .map(|l| indent(line_text(*l)))
        .min()
        .unwrap_or(0);
    // Each target line gets (at, removed, inserted) relative to the document.
    let mut changes: Vec<(usize, usize, &str)> = Vec::new();
    for l in &targets {
        let start = starts[*l];
        let s = line_text(*l);
        if uncomment {
            let at = start + indent(s);
            let rest = &text[at + 2..];
            let removed = if rest.starts_with(' ') { 3 } else { 2 };
            changes.push((at, removed, ""));
        } else {
            changes.push((start + column, 0, "-- "));
        }
    }
    let mut out = String::new();
    let mut cursor = range.start;
    for (at, removed, inserted) in &changes {
        out.push_str(&text[cursor..*at]);
        out.push_str(inserted);
        cursor = at + removed;
    }
    out.push_str(&text[cursor..range.end]);
    // Offsets after an insertion move right with it (a caret on the insertion point too, but not
    // the start of a selection there); offsets inside a removed `--` go to where it was.
    let map = |offset: usize, keep_at: bool| -> usize {
        let mut moved = offset as isize;
        for (at, removed, inserted) in &changes {
            if !inserted.is_empty() {
                if offset > *at || (offset == *at && !keep_at) {
                    moved += inserted.len() as isize;
                }
            } else if offset > *at {
                moved -= (offset - at).min(*removed) as isize;
            }
        }
        moved as usize
    };
    Edit {
        range,
        text: out,
        selections: selections
            .iter()
            .map(|s| map(s.start, !s.is_empty())..map(s.end, false))
            .collect(),
    }
}

/// Alt+Up / Alt+Down (`moveLinesUpAction` / `moveLinesDownAction`). `None` at the edge.
pub fn move_lines(text: &str, selections: &[Range<usize>], down: bool) -> Option<Edit> {
    let starts = line_starts(text);
    let lines = covered_lines(&starts, selections);
    let (first, last) = (lines[0], *lines.last().expect("one line"));
    let count = starts.len();
    if (down && last + 1 >= count) || (!down && first == 0) {
        return None;
    }
    let block = &text[lines_range(text, &starts, first, last)];
    if down {
        let other = &text[lines_range(text, &starts, last + 1, last + 1)];
        let range = lines_range(text, &starts, first, last + 1);
        let shift = other.len() + 1;
        Some(Edit {
            range,
            text: format!("{other}\n{block}"),
            selections: selections
                .iter()
                .map(|s| s.start + shift..s.end + shift)
                .collect(),
        })
    } else {
        let other = &text[lines_range(text, &starts, first - 1, first - 1)];
        let range = lines_range(text, &starts, first - 1, last);
        let shift = other.len() + 1;
        Some(Edit {
            range,
            text: format!("{block}\n{other}"),
            selections: selections
                .iter()
                .map(|s| s.start - shift..s.end - shift)
                .collect(),
        })
    }
}

/// Copy lines up / down (`copyLinesUpAction` / `copyLinesDownAction`): the covered lines are
/// duplicated and the selections move to the copy below (down) or stay on the copy above (up).
pub fn copy_lines(text: &str, selections: &[Range<usize>], down: bool) -> Edit {
    let starts = line_starts(text);
    let lines = covered_lines(&starts, selections);
    let (first, last) = (lines[0], *lines.last().expect("one line"));
    let range = lines_range(text, &starts, first, last);
    let block = &text[range.clone()];
    let shift = if down { block.len() + 1 } else { 0 };
    Edit {
        range: range.clone(),
        text: format!("{block}\n{block}"),
        selections: selections
            .iter()
            .map(|s| s.start + shift..s.end + shift)
            .collect(),
    }
}

/// Ctrl+Shift+K (`deleteLines`): removes the covered lines; the caret goes to the start of the
/// line that takes their place.
pub fn delete_lines(text: &str, selections: &[Range<usize>]) -> Edit {
    let starts = line_starts(text);
    let lines = covered_lines(&starts, selections);
    let (first, last) = (lines[0], *lines.last().expect("one line"));
    let mut range = lines_range(text, &starts, first, last);
    if range.end < text.len() {
        range.end += 1; // the newline after the block
    } else if range.start > 0 {
        range.start -= 1; // the last line: take the newline before it
    }
    let caret = if range.end <= text.len() && starts[first] == range.start {
        range.start
    } else {
        starts[first - 1]
    };
    Edit {
        range,
        text: String::new(),
        selections: std::iter::once(caret..caret).collect(),
    }
}

/// Applies `edit` to `text` (for tests and for checking).
pub fn apply(text: &str, edit: &Edit) -> String {
    format!(
        "{}{}{}",
        &text[..edit.range.start],
        edit.text,
        &text[edit.range.end..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(r: Range<usize>) -> Vec<Range<usize>> {
        std::iter::once(r).collect()
    }

    #[test]
    fn ctrl_d_selects_the_word_then_adds_whole_word_matches() {
        let text = "id, uid, id, id";
        let (sel, words) = add_next_occurrence(text, &one(1..1), false).unwrap();
        assert_eq!((sel.clone(), words), (one(0..2), true));
        let (sel, _) = add_next_occurrence(text, &sel, true).unwrap();
        assert_eq!(sel, vec![0..2, 9..11], "uid is skipped");
        let (sel, _) = add_next_occurrence(text, &sel, true).unwrap();
        assert_eq!(sel, vec![0..2, 9..11, 13..15]);
        assert_eq!(add_next_occurrence(text, &sel, true), None, "all taken");
        // From a typed selection, matches inside words count too, and the search wraps.
        let (sel, _) = add_next_occurrence(text, &one(9..11), false).unwrap();
        assert_eq!(sel, vec![9..11, 13..15]);
        let (sel, _) = add_next_occurrence(text, &sel, false).unwrap();
        assert_eq!(sel, vec![9..11, 13..15, 0..2]);
    }

    #[test]
    fn ctrl_shift_l_selects_every_occurrence_keeping_the_current_first() {
        let text = "a.id = b.id and c.id";
        assert_eq!(
            all_occurrences(text, &(9..9)),
            Some(vec![9..11, 2..4, 18..20])
        );
        assert_eq!(all_occurrences("  ", &(1..1)), None);
    }

    #[test]
    fn ctrl_slash_comments_at_the_smallest_indent_and_uncomments() {
        let text = "select 1\n  from t\n\n    where x";
        let all = one(0..text.len());
        let edit = toggle_comment(text, &all);
        assert_eq!(
            apply(text, &edit),
            "-- select 1\n--   from t\n\n--     where x",
            "the blank line is left alone"
        );
        let back = toggle_comment(&apply(text, &edit), &edit.selections);
        assert_eq!(apply(&apply(text, &edit), &back), text);
    }

    #[test]
    fn comments_toggle_back_and_keep_the_caret_on_its_text() {
        let text = "select 1\nfrom t";
        let edit = toggle_comment(text, &one(12..12));
        assert_eq!(apply(text, &edit), "select 1\n-- from t");
        assert_eq!(edit.selections, one(15..15), "caret stays after `fro`");
        let back = toggle_comment(&apply(text, &edit), &edit.selections);
        assert_eq!(apply(&apply(text, &edit), &back), text);
        assert_eq!(back.selections, one(12..12));
    }

    #[test]
    fn alt_arrows_move_the_covered_lines() {
        let text = "a\nbb\nccc";
        let down = move_lines(text, &one(0..0), true).unwrap();
        assert_eq!(apply(text, &down), "bb\na\nccc");
        assert_eq!(down.selections, one(3..3));
        let up = move_lines(text, &one(6..7), false).unwrap();
        assert_eq!(apply(text, &up), "a\nccc\nbb");
        assert_eq!(up.selections, one(3..4));
        assert_eq!(move_lines(text, &one(0..0), false), None);
        assert_eq!(move_lines(text, &one(6..6), true), None);
    }

    #[test]
    fn lines_copy_and_delete() {
        let text = "a\nbb\nccc";
        let copy = copy_lines(text, &one(3..3), true);
        assert_eq!(apply(text, &copy), "a\nbb\nbb\nccc");
        assert_eq!(copy.selections, one(6..6));
        let del = delete_lines(text, &one(3..3));
        assert_eq!(apply(text, &del), "a\nccc");
        assert_eq!(del.selections, one(2..2));
        let last = delete_lines(text, &one(6..6));
        assert_eq!(apply(text, &last), "a\nbb");
        assert_eq!(last.selections, one(2..2));
    }
}
