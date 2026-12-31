//! The time formats of the model and of the database.
//!
//! - The model uses RFC 3339 in UTC with 6 fraction digits and `Z`.
//! - The database uses `YYYY-MM-DD HH:MM:SS` in UTC (`docs/schema.md`).
//!
//! A time from an SDK must be from the year 0001 to 9999-12-30T22:00:00Z.
//! RFC 3339 has no year after 9999, and the app cannot read a later time
//! from the database. The readers return `None` for a time outside this
//! range, and the caller uses the time when the server received the event.

use chrono::{DateTime, Datelike, NaiveDateTime, SecondsFormat, TimeZone, Timelike, Utc};
use serde_json::Value;

/// A time in UTC.
pub type Time = DateTime<Utc>;

/// Formats a time for the model: `2026-12-11T10:00:00.250000Z`.
pub fn to_model(time: &Time) -> String {
    time.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Formats a time for a database column: `2026-12-11 10:00:00`.
pub fn to_db(time: &Time) -> String {
    time.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// The start of the hour of a time, in the database format.
pub fn hour_to_db(time: &Time) -> String {
    time.format("%Y-%m-%d %H:00:00").to_string()
}

/// The last time that the app can read from the database, in Unix seconds:
/// 9999-12-30T22:00:00Z, the maximum of `jiff::Timestamp`. An event with a
/// later time makes each page that reads it fail.
const LAST_SECOND: i64 = 253_402_207_200;

/// The time when it is from the year 0001 to `LAST_SECOND`.
fn in_range(time: Time) -> Option<Time> {
    let last = DateTime::from_timestamp(LAST_SECOND, 0)?;
    (time.year() >= 1 && time <= last).then_some(time)
}

/// Moves a time by a duration, for the clock correction of the protocol v1.
/// A result outside the range of `in_range` is `None`.
pub fn shift(time: &Time, by: chrono::TimeDelta) -> Option<Time> {
    time.checked_add_signed(by).and_then(in_range)
}

/// Converts a Unix time in seconds to a time. It rounds to the nearest
/// microsecond. A time outside the range of `in_range` is `None`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`micros` is a whole number in the range of i64"
)]
pub fn from_unix_seconds(seconds: f64) -> Option<Time> {
    if !seconds.is_finite() {
        return None;
    }
    let micros = (seconds * 1_000_000.0).round();
    if micros.abs() > 1.0e17 {
        return None;
    }
    Utc.timestamp_micros(micros as i64).single().and_then(in_range)
}

/// Reads an RFC 3339 time. A time with no zone is UTC. The fraction is
/// rounded to the nearest microsecond. A time outside the range of
/// `in_range` is `None`.
pub fn parse_text(text: &str) -> Option<Time> {
    let text = text.trim();
    let time = if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        time.with_timezone(&Utc)
    } else {
        let naive = NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
            .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f"))
            .ok()?;
        Utc.from_utc_datetime(&naive)
    };
    round_to_micros(time).and_then(in_range)
}

/// Reads a time value of an SDK: a Unix time in seconds (a number or a
/// numeric string) or an RFC 3339 string.
pub fn parse_value(value: &Value) -> Option<Time> {
    match value {
        Value::Number(number) => from_unix_seconds(number.as_f64()?),
        Value::String(text) => match text.trim().parse::<f64>() {
            Ok(seconds) => from_unix_seconds(seconds),
            Err(_) => parse_text(text),
        },
        _ => None,
    }
}

/// Rounds a time to the nearest microsecond. It is `None` when the result
/// is after the last time that chrono can hold. The arithmetic is checked:
/// a time from an SDK must never stop the worker with a panic.
fn round_to_micros(time: Time) -> Option<Time> {
    let nanos = time.nanosecond() % 1_000_000_000;
    let rest = nanos % 1000;
    let base = time.checked_sub_signed(chrono::Duration::nanoseconds(i64::from(rest)))?;
    if rest >= 500 {
        base.checked_add_signed(chrono::Duration::microseconds(1))
    } else {
        Some(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unix_float_rounds_to_the_microsecond() {
        let time = from_unix_seconds(1_796_983_500.118).unwrap();
        assert_eq!(to_model(&time), "2026-12-11T10:05:00.118000Z");
        assert_eq!(to_db(&time), "2026-12-11 10:05:00");
        assert_eq!(hour_to_db(&time), "2026-12-11 10:00:00");
    }

    #[test]
    fn an_offset_becomes_utc() {
        let time = parse_text("2026-12-11T12:00:00.1234567+02:00").unwrap();
        assert_eq!(to_model(&time), "2026-12-11T10:00:00.123457Z");
    }

    #[test]
    fn a_time_with_no_zone_is_utc() {
        let time = parse_text("2026-12-11T10:00:00").unwrap();
        assert_eq!(to_model(&time), "2026-12-11T10:00:00.000000Z");
    }

    #[test]
    fn values_can_be_numbers_or_strings() {
        assert_eq!(
            to_model(&parse_value(&serde_json::json!(1_796_983_200.25)).unwrap()),
            "2026-12-11T10:00:00.250000Z"
        );
        assert_eq!(
            to_model(&parse_value(&serde_json::json!("1796983200.25")).unwrap()),
            "2026-12-11T10:00:00.250000Z"
        );
        assert_eq!(
            to_model(&parse_value(&serde_json::json!("2026-12-11T10:00:00.25Z")).unwrap()),
            "2026-12-11T10:00:00.250000Z"
        );
        assert!(parse_value(&serde_json::json!("yesterday")).is_none());
        assert!(parse_value(&serde_json::json!(null)).is_none());
    }

    #[test]
    fn the_largest_chrono_year_does_not_panic() {
        // The fraction rounds up, past the last time that chrono can hold.
        assert!(parse_text("+262142-12-31T23:59:59.9999999").is_none());
        assert!(parse_value(&serde_json::json!("+262142-12-31T23:59:59.9999999")).is_none());
        assert!(parse_text("+262142-12-31T23:59:59.9999999Z").is_none());
        assert!(round_to_micros(DateTime::<Utc>::MAX_UTC).is_none());
    }

    #[test]
    fn only_the_years_0001_to_9999_are_read() {
        assert!(parse_text("+10000-01-01T00:00:00Z").is_none());
        assert!(parse_text("+10000-01-01T00:00:00").is_none());
        assert!(parse_text("-0001-01-01T00:00:00").is_none());
        assert!(parse_text("0000-12-31T23:59:59").is_none());
        // 9999-12-31T23:59:59.9999995 rounds into the year 10000.
        assert!(parse_text("9999-12-31T23:59:59.9999995").is_none());
        // The app cannot read a time after 9999-12-30T22:00:00Z from the database.
        assert!(parse_text("9999-12-31T23:59:59.999999Z").is_none());
        assert!(parse_text("9999-12-30T22:00:01Z").is_none());
        assert!(parse_text("9999-12-30T22:00:00.000001Z").is_none());
        assert!(parse_text("9999-12-30T23:00:00-01:00").is_none());
        assert_eq!(
            parse_text("9999-12-30T22:00:00Z").map(|t| to_model(&t)).as_deref(),
            Some("9999-12-30T22:00:00.000000Z")
        );
        let last = parse_text("9999-12-30T22:00:00Z").unwrap();
        assert!(shift(&last, chrono::TimeDelta::seconds(1)).is_none());
        assert_eq!(
            parse_text("0001-01-01T00:00:00Z").map(|t| to_model(&t)).as_deref(),
            Some("0001-01-01T00:00:00.000000Z")
        );
        // Unix times: the year 10000 starts at 253402300800. A Unix time
        // above 1e11 seconds (the year 5138) is already refused.
        assert!(from_unix_seconds(253_402_300_800.0).is_none());
        assert!(from_unix_seconds(99_999_999_999.0).is_some());
        assert!(from_unix_seconds(-62_135_596_801.0).is_none());
        assert!(from_unix_seconds(-62_135_596_800.0).is_some());
        assert!(parse_value(&serde_json::json!(1.0e16)).is_none());
    }
}
