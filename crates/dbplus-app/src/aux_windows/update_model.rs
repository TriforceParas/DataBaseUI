//! Release-note parsing and the update window's phases (no UI).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Loading,
    Ready,
    Downloading,
    Installing,
    Restarting,
    Error,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NoteLine {
    pub heading: bool,
    pub text: String,
}

/// Release notes arrive as Markdown; show them as readable plain lines.
pub fn note_lines(body: &str) -> Vec<NoteLine> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|line| {
            let heading = line.starts_with('#')
                && line
                    .trim_start_matches('#')
                    .starts_with(char::is_whitespace);
            let text = if heading {
                line.trim_start_matches('#').trim_start().to_string()
            } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                format!("• {}", rest.trim_start())
            } else {
                line.to_string()
            };
            NoteLine {
                heading,
                text: strip_inline(&text),
            }
        })
        .collect()
}

/// `**bold**` loses its markers; `[label](url)` keeps its label.
fn strip_inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(['*', '[']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(inner) = tail.strip_prefix("**") {
            if let Some(end) = inner.find("**").filter(|&e| e > 0) {
                out.push_str(&inner[..end]);
                rest = &inner[end + 2..];
                continue;
            }
        } else if let Some(inner) = tail.strip_prefix('[') {
            if let Some(close) = inner.find("](") {
                if let Some(end) = inner[close + 2..].find(')') {
                    out.push_str(&inner[..close]);
                    rest = &inner[close + 2 + end + 1..];
                    continue;
                }
            }
        }
        out.push_str(&tail[..1]);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

pub fn progress_label(phase: Phase, percent: u8) -> Option<String> {
    match phase {
        Phase::Downloading => Some(format!("Downloading… {percent}%")),
        Phase::Installing => Some("Verifying signature and installing…".into()),
        Phase::Restarting => Some("Restarting DB+…".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(heading: bool, text: &str) -> NoteLine {
        NoteLine {
            heading,
            text: text.into(),
        }
    }

    #[test]
    fn markdown_becomes_plain_lines() {
        let body = "## What's new\n\n- **Faster** grid\n* See [the docs](http://x.y) now\n  plain line  \n#nospace";
        assert_eq!(
            note_lines(body),
            vec![
                l(true, "What's new"),
                l(false, "• Faster grid"),
                l(false, "• See the docs now"),
                l(false, "plain line"),
                l(false, "#nospace"),
            ]
        );
        assert!(note_lines("  \n\n").is_empty());
    }

    #[test]
    fn unbalanced_markers_are_kept() {
        assert_eq!(strip_inline("a * b ** c [d"), "a * b ** c [d");
    }

    #[test]
    fn progress_labels() {
        assert_eq!(
            progress_label(Phase::Downloading, 42).as_deref(),
            Some("Downloading… 42%")
        );
        assert_eq!(
            progress_label(Phase::Restarting, 0).as_deref(),
            Some("Restarting DB+…")
        );
        assert_eq!(progress_label(Phase::Ready, 0), None);
    }
}
