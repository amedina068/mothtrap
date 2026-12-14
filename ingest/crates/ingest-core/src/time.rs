//! The time formats of the model and of the database.
//!
//! - The model uses RFC 3339 in UTC with 6 fraction digits and `Z`.
//! - The database uses `YYYY-MM-DD HH:MM:SS` in UTC (`docs/schema.md`).

use chrono::{DateTime, NaiveDateTime, SecondsFormat, TimeZone, Timelike, Utc};
use serde_json::Value;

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

/// Converts a Unix time in seconds to a time. It rounds to the nearest
/// microsecond.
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
    Utc.timestamp_micros(micros as i64).single()
}

/// Converts a Unix time in milliseconds to a time.
pub fn from_unix_millis(millis: f64) -> Option<Time> {
    from_unix_seconds(millis / 1000.0)
}

/// Reads an RFC 3339 time. A time with no zone is UTC. The fraction is
/// rounded to the nearest microsecond.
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
    Some(round_to_micros(time))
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

fn round_to_micros(time: Time) -> Time {
    let nanos = time.nanosecond() % 1_000_000_000;
    let rest = nanos % 1000;
    let base = time - chrono::Duration::nanoseconds(i64::from(rest));
    if rest >= 500 {
        base + chrono::Duration::microseconds(1)
    } else {
        base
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
}
