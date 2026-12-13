//! The Logs tab's rows, filter and paging (port of `useSystemLogs.ts` and `LogTabView.tsx`).

use dbplus_core::ops::logging::AppEvent;

pub const COLUMNS: [&str; 8] = [
    "Time",
    "Level",
    "Event",
    "Component",
    "Outcome",
    "Error Code",
    "Correlation ID",
    "Rows",
];

pub const PAGE_SIZES: [usize; 5] = [10, 20, 50, 100, 500];
pub const DEFAULT_PAGE_SIZE: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRow {
    pub time: String,
    pub level: String,
    pub event: String,
    pub component: String,
    pub outcome: String,
    pub error_code: Option<String>,
    pub correlation_id: String,
    pub rows: Option<i64>,
}

/// The stored timestamp is UTC `YYYY-MM-DD HH:MM:SS`; it is shown in local time like
/// `toLocaleString()` (`12/13/2026, 4:05:09 PM`).
pub fn local_time(timestamp: &str) -> String {
    use chrono::TimeZone as _;
    chrono::NaiveDateTime::parse_from_str(timestamp, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|naive| chrono::Local.from_utc_datetime(&naive))
        .map(|t| t.format("%-m/%-d/%Y, %-I:%M:%S %p").to_string())
        .unwrap_or_else(|| timestamp.to_string())
}

pub fn row(event: &AppEvent) -> LogRow {
    LogRow {
        time: local_time(&event.timestamp),
        level: event.level.clone(),
        event: event.event.clone(),
        component: event.component.clone(),
        outcome: event.outcome.clone(),
        error_code: event.error_code.clone().filter(|c| !c.is_empty()),
        correlation_id: event.correlation_id.clone(),
        rows: event.rows_affected,
    }
}

/// The cells of one row; `empty_rows` is what an absent row count shows (`-` in the grid, empty in
/// copies and exports).
pub fn cells(row: &LogRow, empty_rows: &str) -> Vec<String> {
    vec![
        row.time.clone(),
        row.level.clone(),
        row.event.clone(),
        row.component.clone(),
        row.outcome.clone(),
        row.error_code.clone().unwrap_or_else(|| "none".into()),
        row.correlation_id.clone(),
        row.rows
            .map_or_else(|| empty_rows.to_string(), |r| r.to_string()),
    ]
}

/// Rows kept by the "Hide Success" switch.
pub fn visible(rows: &[LogRow], hide_success: bool) -> Vec<&LogRow> {
    rows.iter()
        .filter(|r| !hide_success || !r.outcome.eq_ignore_ascii_case("success"))
        .collect()
}

pub fn total_pages(total: usize, page_size: usize) -> usize {
    total.div_ceil(page_size.max(1)).max(1)
}

/// The slice of a 1-based `page`.
pub fn page_range(total: usize, page: usize, page_size: usize) -> std::ops::Range<usize> {
    let start = (page.max(1) - 1).saturating_mul(page_size).min(total);
    start..(start + page_size).min(total)
}

#[cfg(test)]
mod tests {
    use super::{cells, local_time, page_range, total_pages, visible, LogRow};

    fn log(outcome: &str, rows: Option<i64>) -> LogRow {
        LogRow {
            time: "t".into(),
            level: "info".into(),
            event: "data.read".into(),
            component: "data_grid".into(),
            outcome: outcome.into(),
            error_code: None,
            correlation_id: "c".into(),
            rows,
        }
    }

    #[test]
    fn hide_success_keeps_failures_and_cancellations() {
        let all = [
            log("success", None),
            log("error", None),
            log("cancelled", None),
        ];
        assert_eq!(visible(&all, false).len(), 3);
        let kept = visible(&all, true);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].outcome, "error");
    }

    #[test]
    fn cells_show_none_and_a_placeholder_for_missing_values() {
        let c = cells(&log("success", None), "-");
        assert_eq!(c[5], "none");
        assert_eq!(c[7], "-");
        assert_eq!(cells(&log("success", Some(12)), "")[7], "12");
        assert_eq!(cells(&log("success", None), "")[7], "");
    }

    #[test]
    fn paging_clamps_to_the_data() {
        assert_eq!(total_pages(0, 50), 1);
        assert_eq!(total_pages(101, 50), 3);
        assert_eq!(page_range(101, 3, 50), 100..101);
        assert_eq!(page_range(10, 5, 50), 10..10);
        assert_eq!(page_range(101, 1, 50), 0..50);
    }

    #[test]
    fn unparsable_timestamps_are_shown_as_stored() {
        assert_eq!(local_time("nonsense"), "nonsense");
        assert!(local_time("2026-12-13 10:00:00").contains("2026"));
    }
}
