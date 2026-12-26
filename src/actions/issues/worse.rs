//! The rule of "mute until it gets worse".
//!
//! A muted issue comes back when 60 minutes have 10 times the events of its busiest hour before the
//! mute, and at least 50 events. A simulation of 30 days with 200 issues of each kind selected the two
//! numbers:
//!
//! - Steady errors from 5 each day to 1,000 each hour, and errors with retries many times each day,
//!   never came back.
//! - A growth of 10% each day came back after 27 days. A growth of 3% each day did not.
//! - An outage came back in its first hour: from 5 events each day to 60 each hour, and from 10 to 400
//!   each hour.
//! - A rare error with groups of 30 events came back in 14% of the cases, and with a minimum of 100 in
//!   6%. The minimum of 100 did not see the outage of 60 events each hour.

use laravel::db;
use laravel::time::{Timestamp, ToSpan};

use crate::models::IssueId;
use crate::support::utc;

/// The issue is worse with this many times its busiest hour...
const TIMES: i64 = 10;

/// ...and with at least this many events in 60 minutes. A rare error with some retries stays quiet.
const MIN_EVENTS: i64 = 50;

/// The hourly counts that the rule reads. A job of each month is in them.
const HISTORY_DAYS: i64 = 30;

/// A person often mutes an issue that started some minutes before. Its hour is not full, so the last
/// minutes give the events of a full hour.
const RECENT_MINUTES: i64 = 10;

/// The most stored events that the rule counts in the last minutes, so a project with no limit for
/// each issue does not wait.
const MAX_RECENT_ROWS: i64 = 10_000;

/// The events in 60 minutes that end the mute.
pub fn target(usual: i64) -> i64 {
    usual.saturating_mul(TIMES).max(MIN_EVENTS)
}

/// The events of the busiest hour of the issue until now. `first_seen` is the time of its first event.
pub async fn usual_events(issue_id: IssueId, first_seen: Timestamp) -> laravel::Result<i64> {
    let now = utc::now();
    let age = laravel::now().timestamp().as_second() - first_seen.as_second();
    let first_hour = now.checked_sub(HISTORY_DAYS.days())?;
    let recent = now.checked_sub(RECENT_MINUTES.minutes())?;

    let busiest = db::query!(
        "SELECT CAST(COALESCE(MAX(count), 0) AS BIGINT) FROM issue_hourly_counts \
         WHERE issue_id = {issue_id} AND hour >= {first_hour}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    let stored = db::query!(
        "SELECT COUNT(*) FROM (SELECT 1 FROM events \
         WHERE issue_id = {issue_id} AND received_at >= {recent} LIMIT {MAX_RECENT_ROWS}) AS recent"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    let sampled = db::query!(
        "SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_sampled_counts \
         WHERE issue_id = {issue_id} AND bucket >= {recent}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();

    Ok(busiest.max(events_of_an_hour(stored.saturating_add(sampled), age)))
}

/// The events of a full hour at the rate of the last minutes. An issue of less than `RECENT_MINUTES`
/// has events only in the seconds of its age. A part of an event counts as one, so the target is not
/// too low. The first events of an issue often come together, so an age of less than one minute counts
/// as one minute.
fn events_of_an_hour(recent: i64, age_seconds: i64) -> i64 {
    let seconds = age_seconds.clamp(60, RECENT_MINUTES * 60);

    recent.saturating_mul(3600).saturating_add(seconds - 1) / seconds
}

#[cfg(test)]
mod tests {
    use super::{events_of_an_hour, target};

    #[test]
    fn the_target_is_ten_times_the_busiest_hour_and_at_least_50() {
        assert_eq!([0, 1, 5, 6, 400].map(target), [50, 50, 50, 60, 4000]);
        assert_eq!(target(i64::MAX), i64::MAX);
    }

    #[test]
    fn the_rate_reads_the_age_of_a_new_issue() {
        // 100 events each minute, with an age of 2, 9 and 30 minutes.
        assert_eq!(events_of_an_hour(200, 120), 6000);
        assert_eq!(events_of_an_hour(900, 540), 6000);
        assert_eq!(events_of_an_hour(1000, 1800), 6000);
        // Less than one minute, a clock that went back, and a part of an event.
        assert_eq!(events_of_an_hour(67, 40), 4020);
        assert_eq!(events_of_an_hour(67, -5), 4020);
        assert_eq!(events_of_an_hour(1, 570), 7);
        assert_eq!(events_of_an_hour(0, 40), 0);
    }
}
