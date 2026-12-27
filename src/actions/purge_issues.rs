//! Deletes the rows of the deleted issues in small steps. `actions::issues::delete` hid the issues
//! before.
//!
//! **The ingest.** SQLite has one writer, and the ingest writes with it. Each step is one or more
//! short transactions, and the purge then waits as long as the step took, and at least 100 ms on
//! SQLite. So the ingest gets at least one half of the write time.
//!
//! **The alerts.** The worker runs one job at a time, so an alert waits for each job before it. One
//! chain of jobs purges all the deleted issues, however many a person selected: a run works for at
//! most `PurgeIssues::BUDGET`, then queues the next run behind the waiting alerts. Each delete starts
//! a new chain, and the name of the newest chain is in the cache. A job of an older chain stops before
//! its next step and queues nothing. So the queue never has two chains that add up, and an alert waits
//! for one run at most.

use std::time::{Duration, Instant};

use laravel::prelude::*;
use laravel::{cache, db};

use super::prune_events;
use crate::jobs::PurgeIssues;
use crate::models::IssueId;

/// The events of one step. An event of 100 KB makes the step slower, and the wait after it longer.
pub const STEP: u32 = 500;

/// The rows of `issue_terms` of one step. An issue can have one row for each user.
pub(crate) const TERM_STEP: u32 = 5000;

/// The rows of `issue_sampled_counts` of one step.
const COUNT_STEP: u32 = 5000;

/// The cache key with the name of the newest chain.
const CHAIN: &str = "mothtrap:issue-purge";

/// The time that the cache keeps the name. A chain that is still alive then writes its name again.
const CHAIN_DAYS: i64 = 30;

/// The result of one run of `purge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// No deleted issue is left.
    Done,
    /// The run used its time. Run it again.
    More,
    /// A newer chain does the work.
    Replaced,
}

/// Starts a chain that purges all the deleted issues. It replaces the chain that runs now, if there
/// is one. Call it after the commit of the delete.
pub async fn start() -> laravel::Result<()> {
    let chain = laravel::str::uuid().to_string();
    // The name goes first. When two deletes start at the same time, the newest name has its job.
    cache::put(CHAIN, &chain, CHAIN_DAYS.days()).await?;

    PurgeIssues { chain }.dispatch().await?;

    Ok(())
}

/// True for the newest chain. The cache can lose the name, for example after `cache:clear`. The first
/// chain that asks then becomes the newest one.
async fn is_newest(chain: &str) -> laravel::Result<bool> {
    let newest: Option<String> = cache::get(CHAIN).await?;
    if let Some(newest) = newest {
        return Ok(newest == chain);
    }

    cache::add(CHAIN, chain, CHAIN_DAYS.days()).await
}

/// Deletes the rows of the deleted issues, the oldest delete first, until `budget` is over. An issue
/// that no person deleted keeps its rows. A run that stopped at any point can start again.
pub async fn purge(chain: &str, step: u32, budget: Duration) -> laravel::Result<Progress> {
    let start = Instant::now();

    loop {
        if !is_newest(chain).await? {
            return Ok(Progress::Replaced);
        }

        let step_start = Instant::now();
        if !purge_step(step).await? {
            return Ok(Progress::Done);
        }

        if start.elapsed() >= budget {
            return Ok(Progress::More);
        }
        prune_events::pause_after(step_start.elapsed()).await;
    }
}

/// Does one step, and returns false when no deleted issue is left.
async fn purge_step(limit: u32) -> laravel::Result<bool> {
    // The charts of the project read the hourly counts, so these go first, for each deleted issue.
    let with_counts = db::query!(
        "SELECT id FROM issues WHERE deleted_at IS NOT NULL \
         AND EXISTS (SELECT 1 FROM issue_hourly_counts WHERE issue_id = issues.id) \
         ORDER BY deleted_at, id LIMIT 1"
    )
    .scalar::<i64>()
    .await?;
    if let Some(id) = with_counts {
        db::query!("DELETE FROM issue_hourly_counts WHERE issue_id = {id}")
            .delete()
            .await?;
        return Ok(true);
    }

    let oldest = db::query!("SELECT id FROM issues WHERE deleted_at IS NOT NULL ORDER BY deleted_at, id LIMIT 1")
        .scalar::<i64>()
        .await?;
    let Some(issue_id) = oldest.map(IssueId::new) else {
        return Ok(false);
    };

    if delete_events(issue_id, limit).await? < u64::from(limit)
        && delete_sampled_counts(issue_id).await? < u64::from(COUNT_STEP)
        && delete_terms(issue_id).await? < u64::from(TERM_STEP)
    {
        // The foreign keys delete the few rows that are left: the comments, the activity, the signals,
        // the filter pairs, the tickets and the suspect commits.
        db::query!("DELETE FROM issues WHERE id = {issue_id} AND deleted_at IS NOT NULL")
            .delete()
            .await?;
    }

    Ok(true)
}

/// Deletes the oldest events of the issue with their tags, and returns the count.
async fn delete_events(issue_id: IssueId, limit: u32) -> laravel::Result<u64> {
    let ids: Vec<i64> =
        db::query!("SELECT id FROM events WHERE issue_id = {issue_id} ORDER BY received_at, id LIMIT {limit}")
            .select_as::<i64>()
            .await?;
    if ids.is_empty() {
        return Ok(0);
    }

    let count = ids.len() as u64;
    prune_events::delete_event_rows(ids).await?;

    Ok(count)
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

/// Deletes the first rows of `issue_terms` of the issue, and returns the count.
async fn delete_terms(issue_id: IssueId) -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM issue_terms WHERE issue_id = {issue_id} AND (kind, value) <= \
         (SELECT kind, value FROM (SELECT kind, value FROM issue_terms WHERE issue_id = {issue_id} \
         ORDER BY kind, value LIMIT {TERM_STEP}) AS first_rows ORDER BY kind DESC, value DESC LIMIT 1)"
    )
    .delete()
    .await
}

/// True when an issue waits for its purge since `before`. Its chain is gone, for example because an
/// operator cleared the queue. The daily prune then starts a new one.
pub async fn is_left_behind(before: laravel::time::civil::DateTime) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT 1 FROM issues WHERE deleted_at IS NOT NULL AND deleted_at < {before} LIMIT 1")
            .select_one()
            .await?
            .is_some(),
    )
}
