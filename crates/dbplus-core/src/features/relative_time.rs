//! Relative "last opened" labels for the welcome screen (port of `utils/relativeTime.ts`).
//! Times are compared as instants; "days ago" counts local calendar days.

use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeZone, Utc};

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;

/// Parses SQLite's `YYYY-MM-DD HH:MM:SS` UTC timestamps. `None` when missing or invalid.
pub fn parse_sqlite_utc(value: Option<&str>) -> Option<DateTime<Local>> {
    let value = value?.trim().replacen(' ', "T", 1);
    let naive = NaiveDateTime::parse_from_str(&value, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    Some(Utc.from_utc_datetime(&naive).with_timezone(&Local))
}

fn calendar_days_between(earlier: &DateTime<Local>, later: &DateTime<Local>) -> i64 {
    later
        .date_naive()
        .signed_duration_since(earlier.date_naive())
        .num_days()
}

fn plural(count: i64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// `Nov 12` (this year) or `Nov 12, 2025`, as `toLocaleDateString('en-US', …)`.
fn month_day(date: &DateTime<Local>, now: &DateTime<Local>) -> String {
    if date.year() == now.year() {
        date.format("%b %-d").to_string()
    } else {
        date.format("%b %-d, %Y").to_string()
    }
}

/// Compact list label: "Just now", "5 min ago", "2 h ago", "Yesterday", "Mon", "Nov 12".
pub fn format_short_ago(date: &DateTime<Local>, now: &DateTime<Local>) -> String {
    let elapsed = (*now - *date).num_milliseconds();
    if elapsed < MINUTE_MS {
        return "Just now".into();
    }
    if elapsed < HOUR_MS {
        return format!("{} min ago", elapsed / MINUTE_MS);
    }
    let days = calendar_days_between(date, now);
    if days <= 0 {
        return format!("{} h ago", elapsed / HOUR_MS);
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
pub fn format_last_opened(date: &DateTime<Local>, now: &DateTime<Local>) -> String {
    let elapsed = (*now - *date).num_milliseconds();
    if elapsed < MINUTE_MS {
        return "Opened just now".into();
    }
    if elapsed < HOUR_MS {
        return format!("Last opened {} ago", plural(elapsed / MINUTE_MS, "minute"));
    }
    let days = calendar_days_between(date, now);
    if days <= 0 {
        return format!("Last opened {} ago", plural(elapsed / HOUR_MS, "hour"));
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
    use super::{format_last_opened, format_short_ago, parse_sqlite_utc};
    use chrono::{DateTime, Duration, Local, TimeZone};

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .single()
            .expect("unambiguous local time")
    }

    #[test]
    fn parses_sqlite_timestamps_and_rejects_junk() {
        let parsed = parse_sqlite_utc(Some("2026-11-12 08:30:00")).unwrap();
        assert_eq!(
            parsed.with_timezone(&chrono::Utc).to_rfc3339(),
            "2026-11-12T08:30:00+00:00"
        );
        assert!(parse_sqlite_utc(Some("2026-11-12 08:30:00.250")).is_some());
        assert!(parse_sqlite_utc(Some("not a date")).is_none());
        assert!(parse_sqlite_utc(Some("")).is_none());
        assert!(parse_sqlite_utc(None).is_none());
    }

    #[test]
    fn short_labels() {
        let now = at(2026, 12, 13, 15, 0);
        assert_eq!(
            format_short_ago(&(now - Duration::seconds(20)), &now),
            "Just now"
        );
        assert_eq!(
            format_short_ago(&(now - Duration::minutes(5)), &now),
            "5 min ago"
        );
        assert_eq!(format_short_ago(&at(2026, 12, 13, 12, 59), &now), "2 h ago");
        assert_eq!(
            format_short_ago(&at(2026, 12, 12, 23, 0), &now),
            "Yesterday"
        );
        assert_eq!(format_short_ago(&at(2026, 12, 9, 10, 0), &now), "Wed");
        assert_eq!(format_short_ago(&at(2026, 11, 12, 10, 0), &now), "Nov 12");
        assert_eq!(
            format_short_ago(&at(2025, 11, 12, 10, 0), &now),
            "Nov 12, 2025"
        );
    }

    #[test]
    fn sentences() {
        let now = at(2026, 12, 13, 15, 0);
        assert_eq!(
            format_last_opened(&(now - Duration::seconds(5)), &now),
            "Opened just now"
        );
        assert_eq!(
            format_last_opened(&(now - Duration::minutes(1)), &now),
            "Last opened 1 minute ago"
        );
        assert_eq!(
            format_last_opened(&(now - Duration::minutes(12)), &now),
            "Last opened 12 minutes ago"
        );
        assert_eq!(
            format_last_opened(&at(2026, 12, 13, 13, 30), &now),
            "Last opened 1 hour ago"
        );
        assert_eq!(
            format_last_opened(&at(2026, 12, 12, 9, 0), &now),
            "Last opened yesterday"
        );
        assert_eq!(
            format_last_opened(&at(2026, 12, 8, 9, 0), &now),
            "Last opened on Tuesday"
        );
        assert_eq!(
            format_last_opened(&at(2026, 10, 1, 9, 0), &now),
            "Last opened on Oct 1"
        );
        assert_eq!(
            format_last_opened(&at(2024, 10, 1, 9, 0), &now),
            "Last opened on Oct 1, 2024"
        );
    }

    #[test]
    fn past_midnight_counts_as_yesterday_even_within_24_hours() {
        let now = at(2026, 12, 13, 0, 30);
        assert_eq!(
            format_short_ago(&at(2026, 12, 12, 23, 50), &now),
            "40 min ago"
        );
        assert_eq!(
            format_short_ago(&at(2026, 12, 12, 20, 0), &now),
            "Yesterday"
        );
    }
}
