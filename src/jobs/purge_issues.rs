use std::time::Duration;

use laravel::queue::{Queueable, job};

use crate::actions::prune_events;
use crate::actions::purge_issues::{self, Progress};

/// Deletes the rows of the deleted issues in small steps, then the issue rows. A run stops after
/// `BUDGET` and queues the next run of its chain, so an alert in the queue waits for one run at most.
/// `actions::purge_issues` gives the rules of the chain.
#[derive(Queueable)]
pub struct PurgeIssues {
    pub chain: String,
}

impl PurgeIssues {
    pub const BUDGET: Duration = Duration::from_secs(5);
}

#[job(name = "mothtrap.issues.purge", tries = 3, timeout = 5.minutes())]
impl PurgeIssues {
    pub async fn handle(self) -> laravel::Result<()> {
        match purge_issues::purge(&self.chain, purge_issues::STEP, Self::BUDGET).await? {
            Progress::More => {
                PurgeIssues { chain: self.chain }.dispatch().await?;
            }
            Progress::Done => prune_events::checkpoint_sqlite_wal().await,
            Progress::Replaced => {}
        }

        Ok(())
    }
}
