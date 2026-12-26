//! The mutes that the ingest ends: "until it gets worse" and "until 100 more events". Each event of a
//! muted issue comes here before it goes in, because the event that ends the mute always keeps its
//! details. `actions::issues::worse` has the rule of the first one.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use laravel::db::{Row, Transaction};
use laravel::time::Timestamp;

use super::{BatchState, IssueState, LOCK_ISSUE, NewEvent, db_time, issue_state, q};
use crate::models::MuteCondition;

/// The window of `MuteCondition::Worse`.
const WINDOW_MINUTES: i64 = 60;

/// A muted issue whose mute ends with an event.
#[derive(Debug, Clone)]
pub(super) struct Mute {
    issue_id: i64,
    pub(super) condition: MuteCondition,
    pub(super) target: i64,
    /// `times_seen` at the mute.
    pub(super) baseline: i64,
    /// The events of the busiest hour before the mute, for `MuteCondition::Worse`.
    usual: Option<i64>,
    muted_at: Option<DateTime<Utc>>,
    times_seen: i64,
}

/// The mute that an event ended, and the count that ended it.
#[derive(Debug, Clone)]
pub(super) struct Ended {
    pub(super) mute: Mute,
    pub(super) count: i64,
}

impl Ended {
    /// The part of the signal data and of the activity row. The page and the alert say from it why the
    /// issue came back.
    pub(super) fn data(&self) -> serde_json::Value {
        let mut data = serde_json::json!({ "condition": self.mute.condition.as_str(), "count": self.count });
        if let Some(usual) = self.mute.usual {
            data["usual"] = usual.into();
        }
        if let Some(muted_at) = self.mute.muted_at {
            data["muted_at"] = muted_at.format("%Y-%m-%dT%H:%M:%SZ").to_string().into();
        }
        data
    }
}

/// The events of a muted issue in its window, with the events of this batch.
#[derive(Debug, Clone, Copy)]
pub(super) enum InWindow {
    /// The events of this clock hour and of the hour before. The window has this many or fewer.
    AtMost(i64),
    Exactly(i64),
}

/// The window of each muted issue. The batch reads the database one or two times for each one.
pub(super) type Windows = HashMap<i64, InWindow>;

impl Mute {
    /// Reads `mute_condition`, `mute_target`, `mute_baseline`, `mute_usual`, `muted_at` and
    /// `times_seen`, which start at the column `first`. Another mute is `None`.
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
            usual: row.try_get(first + 3)?,
            muted_at: row
                .try_get::<Option<Timestamp>>(first + 4)?
                .and_then(|time| DateTime::from_timestamp(time.as_second(), 0)),
            times_seen: row.try_get(first + 5)?,
        }))
    }

    /// The end of the mute, when the `count` events of `event` reach the target.
    pub(super) async fn ended_by(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        event: &NewEvent,
        count: i64,
        state: &mut BatchState<'_>,
    ) -> laravel::Result<Option<Ended>> {
        let since_mute = self.times_seen + count - self.baseline;
        let reached = match self.condition {
            MuteCondition::Events => since_mute,
            // Fewer events than the target came since the mute, so no hour has the target.
            MuteCondition::Worse if since_mute < self.target => since_mute,
            // The events of the second of the mute are in the window, also the ones before the mute.
            MuteCondition::Worse => self.in_window(tx, pg, event, count, state).await?.min(since_mute),
        };

        Ok((reached >= self.target).then(|| Ended {
            mute: self.clone(),
            count: reached,
        }))
    }

    /// The events of the issue in the last hour and after the mute, with the `count` events of
    /// `event`. A number below the target can be too high, but never too low.
    ///
    /// A loop that did not get worse can send events for weeks. The hourly counts are enough for it, and
    /// only an issue near its target reads its events.
    async fn in_window(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        event: &NewEvent,
        count: i64,
        state: &mut BatchState<'_>,
    ) -> laravel::Result<i64> {
        let hour_ago = state.now - Duration::minutes(WINDOW_MINUTES);
        let start = db_time(&self.muted_at.map_or(hour_ago, |muted_at| muted_at.max(hour_ago)));
        // An old record of the spool can come from before the window.
        let counted = if event.received_at >= start { count } else { 0 };

        let before = match state.windows.get(&self.issue_id) {
            Some(before) => *before,
            None => InWindow::AtMost(
                hourly_counts(tx, pg, self.issue_id, &hour_ago).await? + state.not_in_hourly_counts(self.issue_id),
            ),
        };
        let now = match before {
            InWindow::Exactly(before) => InWindow::Exactly(before.saturating_add(counted)),
            InWindow::AtMost(before) if before.saturating_add(count) < self.target => {
                InWindow::AtMost(before.saturating_add(count))
            }
            InWindow::AtMost(_) => {
                let before = events_since(tx, pg, self.issue_id, &start, self.target).await?
                    + state.sampled_since(self.issue_id, &start);
                InWindow::Exactly(before.saturating_add(counted))
            }
        };
        state.windows.insert(self.issue_id, now);

        let (InWindow::AtMost(events) | InWindow::Exactly(events)) = now;
        Ok(events)
    }
}

/// Locks the row of an issue whose mute ends with a count, and reads its state again. Postgres has more
/// than one writer. Without the lock, two writers read the same `times_seen`, each one counts only its
/// own events, and the issue stays muted after its target. The transaction locks each issue one time.
///
/// The next statement of the writer is the UPDATE of the same row, so the lock adds no new order of
/// locks.
pub(super) async fn lock(
    tx: &mut Transaction<'_>,
    issue: IssueState,
    state: &mut BatchState<'_>,
) -> laravel::Result<IssueState> {
    if issue.mute.is_none() || !state.locked.insert(issue.id) {
        return Ok(issue);
    }

    match q(tx, true, LOCK_ISSUE).bind(issue.id).select_one().await? {
        Some(row) => issue_state(&row),
        None => Ok(issue),
    }
}

/// The events of the clock hours since the one of `hour_ago`.
async fn hourly_counts(
    tx: &mut Transaction<'_>,
    pg: bool,
    issue_id: i64,
    hour_ago: &DateTime<Utc>,
) -> laravel::Result<i64> {
    let count = q(
        tx,
        pg,
        "SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_hourly_counts WHERE issue_id = ? AND hour >= ?ts",
    )
    .bind(issue_id)
    .bind(hour_ago.format("%Y-%m-%d %H:00:00").to_string())
    .scalar::<i64>()
    .await?;

    Ok(count.unwrap_or(0))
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
