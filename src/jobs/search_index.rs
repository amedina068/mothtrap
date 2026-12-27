//! The jobs of the issue search: the values of the events of before an upgrade go into `issue_terms`,
//! and the email addresses of a project that hides them go out of it.

use std::time::{Duration, Instant};

use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::{cache, db};

use crate::actions::{prune_events, update_project};
use crate::ingest::store::{BACKFILL_STEP, index_old_events};
use crate::models::ProjectId;

/// The cache key with the name of the chain of jobs that reads the old events.
const CHAIN: &str = "mothtrap:search-index";

/// The time that the cache keeps the name after a run. When the chain is gone for that long, for
/// example because an operator cleared the queue, the schedule starts a new one.
const CHAIN_MINUTES: i64 = 10;

/// The time that one run works. An alert in the queue waits for one run at most.
const BUDGET: Duration = Duration::from_secs(5);

/// Queues the first job of a chain, when old events are left and no chain works. The schedule runs it
/// each minute.
pub async fn queue_search_index() -> laravel::Result<()> {
    let left = db::query!("SELECT 1 FROM search_backfill WHERE finished_at IS NULL")
        .select_one()
        .await?
        .is_some();
    let chain = laravel::str::uuid().to_string();

    if left && cache::add(CHAIN, &chain, CHAIN_MINUTES.minutes()).await? {
        IndexOldEvents { chain }.dispatch().await?;
    }

    Ok(())
}

/// Adds old events to the search for `BUDGET`, then queues the next run of its chain. After each step
/// it waits as long as the step took, so the ingest gets at least one half of the write time.
#[derive(Queueable)]
pub struct IndexOldEvents {
    pub chain: String,
}

#[job(name = "mothtrap.search.index", tries = 3, timeout = 5.minutes())]
impl IndexOldEvents {
    pub async fn handle(self) -> laravel::Result<()> {
        let newest: Option<String> = cache::get(CHAIN).await?;

        if newest.is_some_and(|newest| newest != self.chain) {
            return Ok(());
        }

        let start = Instant::now();

        while start.elapsed() < BUDGET {
            cache::put(CHAIN, &self.chain, CHAIN_MINUTES.minutes()).await?;
            let step = Instant::now();

            if !index_old_events(BACKFILL_STEP).await? {
                prune_events::checkpoint_sqlite_wal().await;
                return Ok(());
            }

            prune_events::pause_after(step.elapsed()).await;
        }

        IndexOldEvents { chain: self.chain }.dispatch().await?;

        Ok(())
    }
}

/// Removes the email addresses of the project from the issue search.
#[derive(Queueable)]
pub struct RemoveEmailTerms {
    pub project_id: ProjectId,
}

#[job(name = "mothtrap.search.remove_emails", tries = 3, timeout = 5.minutes())]
impl RemoveEmailTerms {
    pub async fn handle(self) -> laravel::Result<()> {
        update_project::remove_email_terms(self.project_id).await
    }
}
