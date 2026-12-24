//! The mutes that end with a count: "until 100 more events", "until 100 events in one hour" and
//! "until 10 more users". Each event of a muted issue comes here before it goes in, because the
//! event that ends the mute always keeps its details.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use laravel::db::{Row, Transaction};
use laravel::time::Timestamp;

use super::{BatchState, NewEvent, db_time, q};
use crate::models::MuteCondition;

/// The window of `MuteCondition::EventsPerHour`.
const WINDOW_MINUTES: i64 = 60;

/// A muted issue whose mute ends with a count.
#[derive(Debug, Clone)]
pub(super) struct Mute {
    issue_id: i64,
    pub(super) condition: MuteCondition,
    pub(super) target: i64,
    /// `times_seen` at the mute, or `users_seen` for `MuteCondition::Users`.
    pub(super) baseline: i64,
    muted_at: Option<DateTime<Utc>>,
    times_seen: i64,
    users_seen: i64,
}

/// The mute that an event ended, and the count that ended it.
#[derive(Debug, Clone)]
pub(super) struct Ended {
    pub(super) mute: Mute,
    pub(super) count: i64,
}

impl Ended {
    /// The part of the signal data and of the activity row.
    pub(super) fn data(&self) -> serde_json::Value {
        serde_json::json!({ "condition": self.mute.condition.as_str(), "count": self.count })
    }
}

/// The events of each muted issue in the last hour, with the events of this batch. The batch reads
/// the database one time for each issue.
pub(super) type HourCounts = HashMap<i64, i64>;

impl Mute {
    /// Reads `mute_condition`, `mute_target`, `mute_baseline`, `muted_at`, `times_seen` and
    /// `users_seen`, which start at the column `first`. A mute with no count is `None`.
    pub(super) fn read(row: &Row, issue_id: i64, first: usize) -> laravel::Result<Option<Self>> {
        let condition: Option<String> = row.try_get(first)?;
        let Some(condition) = condition.as_deref().and_then(MuteCondition::parse) else {
            return Ok(None);
        };
        let (Some(target), Some(baseline)) = (row.try_get(first + 1)?, row.try_get(first + 2)?) else {
            return Ok(None);
        };

        Ok(Some(Self {
            issue_id,
            condition,
            target,
            baseline,
            muted_at: row
                .try_get::<Option<Timestamp>>(first + 3)?
                .and_then(|time| DateTime::from_timestamp(time.as_second(), 0)),
            times_seen: row.try_get(first + 4)?,
            users_seen: i64::from(row.try_get::<i32>(first + 5)?),
        }))
    }

    /// The end of the mute, when the `count` events of `event` reach the target. `new_user` says
    /// that the event has a user that the issue did not have.
    pub(super) async fn ended_by(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        event: &NewEvent,
        count: i64,
        new_user: bool,
        state: &mut BatchState<'_>,
    ) -> laravel::Result<Option<Ended>> {
        let since_mute = self.times_seen + count - self.baseline;
        let reached = match self.condition {
            MuteCondition::Events => since_mute,
            MuteCondition::Users => self.users_seen + i64::from(new_user) - self.baseline,
            // Fewer events than the target came since the mute, so no hour has the target.
            MuteCondition::EventsPerHour if since_mute < self.target => since_mute,
            // The events of the second of the mute are in the window, also the ones before the mute.
            MuteCondition::EventsPerHour => self.in_last_hour(tx, pg, event, count, state).await?.min(since_mute),
        };

        Ok((reached >= self.target).then(|| Ended {
            mute: self.clone(),
            count: reached,
        }))
    }

    /// The events of the issue in the last hour and after the mute, with the `count` events of
    /// `event`. The first call of a batch reads the database, and `state` keeps the count.
    async fn in_last_hour(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        event: &NewEvent,
        count: i64,
        state: &mut BatchState<'_>,
    ) -> laravel::Result<i64> {
        let hour_ago = state.now - Duration::minutes(WINDOW_MINUTES);
        let start = db_time(&self.muted_at.map_or(hour_ago, |muted_at| muted_at.max(hour_ago)));
        let before = match state.hours.get(&self.issue_id) {
            Some(before) => *before,
            None => {
                events_since(tx, pg, self.issue_id, &start, self.target).await?
                    + state.sampled_since(self.issue_id, &start)
            }
        };
        // An old record of the spool can come from before the window.
        let counted = if event.received_at >= start { count } else { 0 };
        let in_window = before.saturating_add(counted);
        state.hours.insert(self.issue_id, in_window);

        Ok(in_window)
    }
}

/// The events of the issue since `start`: at most `limit` rows of `events`, and the events with no
/// details. The rows of the second table are for 10 seconds, so the count can be low by a part of 10
/// seconds, never high. The threshold rules count the same way.
async fn events_since(
    tx: &mut Transaction<'_>,
    pg: bool,
    issue_id: i64,
    start: &str,
    limit: i64,
) -> laravel::Result<i64> {
    let stored = q(
        tx,
        pg,
        "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? AND received_at >= ?ts LIMIT ?) AS recent",
    )
    .bind(issue_id)
    .bind(start.to_owned())
    .bind(limit)
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let sampled = q(
        tx,
        pg,
        "SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_sampled_counts \
         WHERE issue_id = ? AND bucket >= ?ts",
    )
    .bind(issue_id)
    .bind(start.to_owned())
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    Ok(stored.saturating_add(sampled))
}
