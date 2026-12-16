//! ED-08 snippet tab stops (Monaco `insertAsSnippet`): after a snippet completion is inserted,
//! its first placeholder is selected; Tab / Shift+Tab move between placeholders, a placeholder
//! used twice (`${2:t}` ... `${2:t}`) is edited in every place at once, and the session ends at
//! the final stop (`$0`, or the end of the snippet), on Escape, or when an edit or the caret leaves
//! the snippet.

use std::ops::Range;

use dbplus_core::features::completion::ParsedSnippet;

#[derive(Debug, Clone, PartialEq)]
pub struct SnippetSession {
    /// The ranges of each stop, in visiting order (1, 2, ... then 0).
    groups: Vec<Vec<Range<usize>>>,
    current: usize,
}

impl SnippetSession {
    /// A session for `snippet` inserted at byte offset `at`, or just the caret position when it
    /// has nothing to visit but the final stop.
    pub fn start(snippet: &ParsedSnippet, at: usize) -> Result<Self, usize> {
        let mut numbers: Vec<u32> = snippet.stops.iter().map(|(n, _)| *n).collect();
        numbers.sort_unstable();
        numbers.dedup();
        // `$0` is visited last; a snippet without one ends after its text.
        let has_final = numbers.first() == Some(&0);
        if has_final {
            numbers.remove(0);
            numbers.push(0);
        }
        let mut groups: Vec<Vec<Range<usize>>> = numbers
            .iter()
            .map(|n| {
                snippet
                    .stops
                    .iter()
                    .filter(|(m, _)| m == n)
                    .map(|(_, r)| r.start + at..r.end + at)
                    .collect()
            })
            .collect();
        if !has_final {
            let end = at + snippet.text.len();
            groups.push(std::iter::once(end..end).collect());
        }
        if groups.len() == 1 {
            return Err(groups[0][0].start);
        }
        Ok(Self { groups, current: 0 })
    }

    /// The ranges to select now.
    pub fn selections(&self) -> &[Range<usize>] {
        &self.groups[self.current]
    }

    /// Whether the session is on its final stop (and so is over).
    pub fn finished(&self) -> bool {
        self.current + 1 == self.groups.len()
    }

    /// Moves to the next stop.
    pub fn next(&mut self) {
        self.current = (self.current + 1).min(self.groups.len() - 1);
    }

    /// Moves to the previous stop.
    pub fn prev(&mut self) {
        self.current = self.current.saturating_sub(1);
    }

    /// The placeholders still ahead, for highlighting.
    pub fn pending(&self) -> impl Iterator<Item = &Range<usize>> {
        self.groups[self.current..self.groups.len() - 1]
            .iter()
            .flatten()
    }

    /// The whole snippet, from its first stop to its last.
    fn span(&self) -> Range<usize> {
        let all = self.groups.iter().flatten();
        let start = all.clone().map(|r| r.start).min().unwrap_or(0);
        let end = all.map(|r| r.end).max().unwrap_or(0);
        start..end
    }

    /// Follows one edit (`start..old_end` replaced, now ending at `new_end`). Returns false when
    /// the edit is outside the current placeholders, which ends the session.
    pub fn edited(&mut self, start: usize, old_end: usize, new_end: usize) -> bool {
        let inside = self.groups[self.current]
            .iter()
            .any(|r| r.start <= start && old_end <= r.end);
        if !inside {
            return false;
        }
        let delta = new_end as isize - old_end as isize;
        let moved = |at: usize| at.saturating_add_signed(delta);
        for range in self.groups.iter_mut().flatten() {
            if range.start <= start && old_end <= range.end {
                // The edited placeholder grows or shrinks.
                range.end = moved(range.end);
            } else if range.start >= old_end {
                *range = moved(range.start)..moved(range.end);
            }
        }
        true
    }

    /// Whether the caret is still within the snippet.
    pub fn contains(&self, caret: usize) -> bool {
        let span = self.span();
        span.start <= caret && caret <= span.end
    }
}

#[cfg(test)]
mod tests {
    use super::SnippetSession;
    use dbplus_core::features::completion::parse_snippet;

    /// One selection.
    fn one(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
        std::iter::once(range).collect()
    }

    #[test]
    fn stops_are_visited_in_number_order_with_the_final_stop_last() {
        let s = parse_snippet("SELECT ${2:*}\nFROM ${1:table}\nLIMIT ${3:100};");
        let mut session = SnippetSession::start(&s, 10).unwrap();
        assert_eq!(session.selections(), one(24..29), "table");
        session.next();
        assert_eq!(session.selections(), one(17..18), "*");
        session.next();
        assert_eq!(session.selections(), one(36..39), "100");
        assert!(!session.finished());
        session.next();
        assert_eq!(session.selections(), one(40..40), "after the snippet");
        assert!(session.finished());
        session.prev();
        assert_eq!(session.selections(), one(36..39));
    }

    #[test]
    fn a_snippet_with_only_a_final_stop_just_places_the_caret() {
        let s = parse_snippet("COUNT($0)");
        assert_eq!(SnippetSession::start(&s, 4), Err(10));
    }

    #[test]
    fn edits_move_later_stops_and_mirror_placeholders() {
        // "JOIN table t ON t.id = other.id" at offset 0.
        let s = parse_snippet("JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = ${4:other}.${5:id}");
        let mut session = SnippetSession::start(&s, 0).unwrap();
        // "table" (5..10) becomes "users".
        assert!(session.edited(5, 10, 10));
        session.next();
        assert_eq!(session.selections(), [11..12, 16..17]);
        // Both "t" become "usr": edits arrive in order, each in the text after the last one.
        assert!(session.edited(11, 12, 14));
        assert_eq!(session.selections(), [11..14, 18..19]);
        assert!(session.edited(18, 19, 21));
        assert_eq!(session.selections(), [11..14, 18..21]);
        session.next();
        assert_eq!(
            session.selections(),
            one(22..24),
            "id after the mirrored edit"
        );
    }

    #[test]
    fn an_edit_outside_the_placeholder_ends_the_session() {
        let s = parse_snippet("FROM ${1:table} $0");
        let mut session = SnippetSession::start(&s, 0).unwrap();
        assert!(!session.edited(0, 0, 1));
        assert!(session.contains(7));
        assert!(!session.contains(30));
    }
}
