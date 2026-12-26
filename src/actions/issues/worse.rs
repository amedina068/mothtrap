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
use laravel::time::{Timestamp, ToSpan, civil};

use crate::models::IssueId;
use crate::support::utc;

/// The issue is worse with this many times its busiest hour...
const TIMES: i64 = 10;

/// ...and with at least this many events in 60 minutes. A rare error with some retries stays quiet.
const MIN_EVENTS: i64 = 50;

/// The hourly counts that the rule reads. A job of each month is in them.
const HISTORY_DAYS: i64 = 30;

/// A person often mutes an error some minutes after its start, or after the start of a storm of an old
/// error. The hour of the storm is not full, so these last minutes give the events of a full hour.
const RECENT_MINUTES: [i64; 4] = [1, 2, 5, 10];

/// The ingest counts the events with no details in steps of this many seconds.
const BUCKET_SECONDS: i64 = 10;

/// The most stored events that the rule counts in the last minutes, so a project with no limit for
/// each issue does not wait.
const MAX_RECENT_ROWS: i64 = 10_000;

/// The events in 60 minutes that end the mute.
pub fn target(usual: i64) -> i64 {
    usual.saturating_mul(TIMES).max(MIN_EVENTS)
}

/// The events of the busiest hour of the issue until now, or of a full hour at its rate now when that is
/// more. `first_seen` is the time of its first event.
pub async fn usual_events(issue_id: IssueId, first_seen: Timestamp) -> laravel::Result<i64> {
    let now = utc::now();
    let age = laravel::now().timestamp().as_second() - first_seen.as_second();
    let first_hour = now.checked_sub(HISTORY_DAYS.days())?;

    let busiest = db::query!(
        "SELECT CAST(COALESCE(MAX(count), 0) AS BIGINT) FROM issue_hourly_counts \
         WHERE issue_id = {issue_id} AND hour >= {first_hour}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();

    Ok(busiest.max(rate_now(recent_events(issue_id, now).await?, age)))
}

/// The events of the issue in each of `RECENT_MINUTES`. Each query reads one part of an index.
async fn recent_events(issue_id: IssueId, now: civil::DateTime) -> laravel::Result<[i64; 4]> {
    let [one, two, five, ten] = RECENT_MINUTES;
    let since = |minutes: i64| now.checked_sub(minutes.minutes());
    let (first, second, third, last) = (since(one)?, since(two)?, since(five)?, since(ten)?);
    // The newest events first, so the limit cannot remove the events of the last minute.
    let stored = db::query!(
        "SELECT CAST(COALESCE(SUM(CASE WHEN received_at >= {first} THEN 1 ELSE 0 END), 0) AS BIGINT), \
         CAST(COALESCE(SUM(CASE WHEN received_at >= {second} THEN 1 ELSE 0 END), 0) AS BIGINT), \
         CAST(COALESCE(SUM(CASE WHEN received_at >= {third} THEN 1 ELSE 0 END), 0) AS BIGINT), \
         COUNT(*) FROM (SELECT received_at FROM events \
         WHERE issue_id = {issue_id} AND received_at >= {last} \
         ORDER BY received_at DESC LIMIT {MAX_RECENT_ROWS}) AS recent"
    )
    .select_as::<(i64, i64, i64, i64)>()
    .await?;

    // A step that started before the minutes can have events in them, so it counts.
    let since = |minutes: i64| now.checked_sub((minutes * 60 + BUCKET_SECONDS).seconds());
    let (first, second, third, last) = (since(one)?, since(two)?, since(five)?, since(ten)?);
    let counted = db::query!(
        "SELECT CAST(COALESCE(SUM(CASE WHEN bucket > {first} THEN count ELSE 0 END), 0) AS BIGINT), \
         CAST(COALESCE(SUM(CASE WHEN bucket > {second} THEN count ELSE 0 END), 0) AS BIGINT), \
         CAST(COALESCE(SUM(CASE WHEN bucket > {third} THEN count ELSE 0 END), 0) AS BIGINT), \
         CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_sampled_counts \
         WHERE issue_id = {issue_id} AND bucket > {last}"
    )
    .select_as::<(i64, i64, i64, i64)>()
    .await?;

    let mut events = [0_i64; 4];
    for (a, b, c, d) in stored.into_iter().chain(counted) {
        for (sum, count) in events.iter_mut().zip([a, b, c, d]) {
            *sum = sum.saturating_add(count);
        }
    }

    Ok(events)
}

/// The events of a full hour at the rate of now: the highest rate of `RECENT_MINUTES`.
///
/// The last 10 minutes always count. The shorter times count only with `MIN_EVENTS` events, so some
/// retries of a rare error do not look like a storm. The time of the first recent event cannot give the
/// start of a storm, because a rare error often has one event some minutes before it.
fn rate_now(events: [i64; 4], age_seconds: i64) -> i64 {
    let [.., all] = events;

    RECENT_MINUTES
        .into_iter()
        .zip(events)
        .filter(|(_, count)| *count >= MIN_EVENTS)
        .map(|(minutes, count)| events_of_an_hour(count, minutes * 60))
        .fold(events_of_an_hour(all, age_seconds), i64::max)
}

/// The events of a full hour when `seconds` have `recent` events. A part of an event counts as one, so
/// the target is not too low. An issue of less than 10 minutes has events only in the seconds of its age.
/// The first events of an issue often come together, so less than one minute counts as one minute.
fn events_of_an_hour(recent: i64, seconds: i64) -> i64 {
    let [shortest, .., longest] = RECENT_MINUTES;
    let seconds = seconds.clamp(shortest * 60, longest * 60);

    recent.saturating_mul(3600).saturating_add(seconds - 1) / seconds
}

#[cfg(test)]
mod tests {
    use super::{events_of_an_hour, rate_now, target};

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

    #[test]
    fn a_new_storm_of_an_old_issue_gives_its_own_rate() {
        const OLD: i64 = 86_400;
        // 100 events each minute for 40 s, 2 min and 9 min, after one event 9 minutes before.
        assert_eq!(rate_now([67, 67, 67, 68], OLD), 4020);
        assert_eq!(rate_now([100, 200, 200, 201], OLD), 6000);
        assert_eq!(rate_now([100, 200, 500, 900], OLD), 6000);
        // 30 events each minute for 2 minutes: the last minute has too few events to be a storm.
        assert_eq!(rate_now([30, 60, 60, 60], OLD), 1800);
        // Some retries of a rare error use the last 10 minutes.
        assert_eq!(rate_now([30, 30, 30, 30], OLD), 180);
        assert_eq!(rate_now([1, 1, 1, 1], OLD), 6);
        // A new issue uses its age.
        assert_eq!(rate_now([10, 10, 10, 10], 40), 600);
        assert_eq!(rate_now([0; 4], OLD), 0);
        assert_eq!(rate_now([i64::MAX; 4], OLD), i64::MAX / 60);
    }
}
