//! Times in UTC. The pages show `YYYY-MM-DDTHH:MM:SSZ`. The database stores `YYYY-MM-DD HH:MM:SS`
//! with no zone on SQLite (see `docs/schema.md`), so the app binds a `civil::DateTime` in UTC for
//! each time that it writes or compares.

use laravel::time::{Timestamp, civil, tz};

/// The page format, for example `2026-12-11T10:00:00Z`.
pub const FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

/// The time in the page format.
pub fn iso(time: Timestamp) -> String {
    time.strftime(FORMAT).to_string()
}

pub fn iso_opt(time: Option<Timestamp>) -> Option<String> {
    time.map(iso)
}

/// The time as `toIso8601String()` of Carbon in UTC, for example `2026-12-14T10:00:00+00:00`.
/// The CLI and the MCP tools use this format, as the PHP app did.
pub fn iso8601(time: Timestamp) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// The time as a wall-clock value in UTC with no fraction of a second, in the format of the ingest.
pub fn civil(time: Timestamp) -> civil::DateTime {
    let start_of_second = Timestamp::from_second(time.as_second()).unwrap_or(time);

    tz::Offset::UTC.to_datetime(start_of_second)
}

/// The current time as `civil`.
pub fn now() -> civil::DateTime {
    civil(laravel::now().timestamp())
}

/// Reads a time in the page format. Any other text, and a date that rolls over (`2026-13-45`), is
/// `None`.
pub fn parse_iso(text: &str) -> Option<Timestamp> {
    let time = civil::DateTime::strptime(FORMAT, text).ok()?;
    let timestamp = tz::Offset::UTC.to_timestamp(time).ok()?;

    (iso(timestamp) == text).then_some(timestamp)
}
