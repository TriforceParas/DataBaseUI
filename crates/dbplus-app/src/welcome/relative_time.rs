//! Relative "last opened" labels (port of `utils/relativeTime.ts`). Weekday and month names are
//! English (`en-US`), as in the React app.

use chrono::{DateTime, Datelike, NaiveDateTime, TimeZone};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

/// Parses SQLite's `YYYY-MM-DD HH:MM:SS` UTC timestamps. `None` when missing or invalid.
pub fn parse_sqlite_utc(value: Option<&str>) -> Option<DateTime<chrono::Utc>> {
    let value = value?.trim();
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|naive| naive.and_utc())
}

fn plural(count: i64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// Whole calendar days between two instants in the zone of `later` (DST-safe).
fn calendar_days_between<Tz: TimeZone>(earlier: &DateTime<Tz>, later: &DateTime<Tz>) -> i64 {
    (later.date_naive() - earlier.date_naive()).num_days()
}

fn month_day<Tz: TimeZone>(date: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let mut text = date.format("%b %-d").to_string();
    if date.year() != now.year() {
        text.push_str(&format!(", {}", date.year()));
    }
    text
}

/// Compact label for lists: "Just now", "5 min ago", "2 h ago", "Yesterday", "Mon", "Nov 12".
pub fn format_short_ago<Tz: TimeZone>(date: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let elapsed = now.timestamp_millis() - date.timestamp_millis();
    if elapsed < MINUTE {
        return "Just now".into();
    }
    if elapsed < HOUR {
        return format!("{} min ago", elapsed / MINUTE);
    }
    let days = calendar_days_between(date, now);
    if days <= 0 {
        return format!("{} h ago", elapsed / HOUR);
    }
    if days == 1 {
        return "Yesterday".into();
    }
    if days < 7 {
        return date.format("%a").to_string();
    }
    month_day(date, now)
}

/// Sentence above the Continue card: "Last opened 12 minutes ago", "Last opened yesterday", …
pub fn format_last_opened<Tz: TimeZone>(date: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let elapsed = now.timestamp_millis() - date.timestamp_millis();
    if elapsed < MINUTE {
        return "Opened just now".into();
    }
    if elapsed < HOUR {
        return format!("Last opened {} ago", plural(elapsed / MINUTE, "minute"));
    }
    let days = calendar_days_between(date, now);
    if days <= 0 {
        return format!("Last opened {} ago", plural(elapsed / HOUR, "hour"));
    }
    if days == 1 {
        return "Last opened yesterday".into();
    }
    if days < 7 {
        return format!("Last opened on {}", date.format("%A"));
    }
    format!("Last opened on {}", month_day(date, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn at(s: &str) -> DateTime<Utc> {
        parse_sqlite_utc(Some(s)).unwrap()
    }

    #[test]
    fn it_parses_sqlite_timestamps_and_rejects_the_rest() {
        assert!(parse_sqlite_utc(Some("2026-12-01 10:30:00")).is_some());
        assert!(parse_sqlite_utc(Some("  2026-12-01 10:30:00 ")).is_some());
        assert!(parse_sqlite_utc(Some("yesterday")).is_none());
        assert!(parse_sqlite_utc(Some("")).is_none());
        assert!(parse_sqlite_utc(None).is_none());
    }

    #[test]
    fn short_labels_step_through_minutes_hours_days() {
        let now = at("2026-12-13 15:00:00");
        assert_eq!(
            format_short_ago(&at("2026-12-13 14:59:30"), &now),
            "Just now"
        );
        assert_eq!(
            format_short_ago(&at("2026-12-13 14:55:00"), &now),
            "5 min ago"
        );
        assert_eq!(
            format_short_ago(&at("2026-12-13 13:00:00"), &now),
            "2 h ago"
        );
        assert_eq!(
            format_short_ago(&at("2026-12-12 23:00:00"), &now),
            "Yesterday"
        );
        assert_eq!(format_short_ago(&at("2026-12-10 09:00:00"), &now), "Thu");
        assert_eq!(format_short_ago(&at("2026-11-12 09:00:00"), &now), "Nov 12");
        assert_eq!(
            format_short_ago(&at("2025-11-12 09:00:00"), &now),
            "Nov 12, 2025"
        );
    }

    #[test]
    fn a_calendar_day_boundary_beats_the_24_hour_rule() {
        // Ten hours ago but on the previous calendar day is "Yesterday", not "10 h ago".
        let now = at("2026-12-13 05:00:00");
        assert_eq!(
            format_short_ago(&at("2026-12-12 19:00:00"), &now),
            "Yesterday"
        );
    }

    #[test]
    fn last_opened_sentences() {
        let now = at("2026-12-13 15:00:00");
        assert_eq!(
            format_last_opened(&at("2026-12-13 14:59:59"), &now),
            "Opened just now"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-13 14:59:00"), &now),
            "Last opened 1 minute ago"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-13 14:48:00"), &now),
            "Last opened 12 minutes ago"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-13 14:00:00"), &now),
            "Last opened 1 hour ago"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-13 09:00:00"), &now),
            "Last opened 6 hours ago"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-12 09:00:00"), &now),
            "Last opened yesterday"
        );
        assert_eq!(
            format_last_opened(&at("2026-12-09 09:00:00"), &now),
            "Last opened on Wednesday"
        );
        assert_eq!(
            format_last_opened(&at("2026-10-01 09:00:00"), &now),
            "Last opened on Oct 1"
        );
        assert_eq!(
            format_last_opened(&at("2024-10-01 09:00:00"), &now),
            "Last opened on Oct 1, 2024"
        );
    }
}
