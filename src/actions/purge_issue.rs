//! Deletes the rows of a deleted issue in small steps. `actions::issues::delete` hid the issue before.
//!
//! SQLite has one writer, and the ingest writes with it. Each step is one short transaction, and the
//! purge then waits as long as the step took. So the ingest gets at least one half of the write time.

use std::time::{Duration, Instant};

use laravel::db;

use crate::models::IssueId;
use crate::support::transaction;

/// The events of one step. An event of 100 KB makes the step slower, and the wait after it longer.
pub const STEP: i64 = 500;

/// The rows of `issue_sampled_counts` of one step.
const COUNT_STEP: i64 = 5000;

/// The result of one run of `purge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The issue and all its rows are gone.
    Done,
    /// The run used its time. Run it again.
    More,
}

/// Deletes the rows of the issue until `budget` is over. An issue that no person deleted keeps its
/// rows. A run that stopped at any point can start again.
pub async fn purge(issue_id: IssueId, step: i64, budget: Duration) -> laravel::Result<Progress> {
    let start = Instant::now();
    let is_deleted = db::query!("SELECT 1 FROM issues WHERE id = {issue_id} AND deleted_at IS NOT NULL")
        .select_one()
        .await?
        .is_some();
    if !is_deleted {
        return Ok(Progress::Done);
    }

    // The charts of the project read the hourly counts, so these go first.
    db::query!("DELETE FROM issue_hourly_counts WHERE issue_id = {issue_id}")
        .delete()
        .await?;

    loop {
        let step_start = Instant::now();
        if delete_events(issue_id, step).await? == 0 && delete_sampled_counts(issue_id).await? == 0 {
            break;
        }

        if start.elapsed() >= budget {
            return Ok(Progress::More);
        }
        tokio::time::sleep(step_start.elapsed()).await;
    }

    // The foreign keys delete the few rows that are left: the comments, the activity, the signals, the
    // filter pairs, the tickets and the suspect commits.
    db::query!("DELETE FROM issues WHERE id = {issue_id} AND deleted_at IS NOT NULL")
        .delete()
        .await?;

    Ok(Progress::Done)
}

/// Deletes the oldest events of the issue with their tags, and returns the count.
async fn delete_events(issue_id: IssueId, limit: i64) -> laravel::Result<u64> {
    let ids: Vec<i64> =
        db::query!("SELECT id FROM events WHERE issue_id = {issue_id} ORDER BY received_at, id LIMIT {limit}")
            .select_as::<i64>()
            .await?;
    if ids.is_empty() {
        return Ok(0);
    }

    transaction::write(async |_| {
        db::query!("DELETE FROM event_tags WHERE event_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM events WHERE id IN ({...ids})").delete().await
    })
    .await
}

/// Deletes the oldest rows of `issue_sampled_counts` of the issue, and returns the count. A storm of 8
/// days has 69,000 rows for each level and environment.
async fn delete_sampled_counts(issue_id: IssueId) -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM issue_sampled_counts WHERE issue_id = {issue_id} AND bucket <= \
         (SELECT MAX(bucket) FROM (SELECT bucket FROM issue_sampled_counts WHERE issue_id = {issue_id} \
         ORDER BY bucket LIMIT {COUNT_STEP}) AS oldest)"
    )
    .delete()
    .await
}

/// The deleted issues whose job is gone, for example because an operator cleared the queue. The daily
/// prune starts their job again.
pub async fn left_behind(before: laravel::time::civil::DateTime) -> laravel::Result<Vec<IssueId>> {
    Ok(
        db::query!("SELECT id FROM issues WHERE deleted_at IS NOT NULL AND deleted_at < {before} ORDER BY id")
            .select_as::<i64>()
            .await?
            .into_iter()
            .map(IssueId::new)
            .collect(),
    )
}
