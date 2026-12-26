use std::time::Duration;

use laravel::queue::{Queueable, job};

use crate::actions::prune_events;
use crate::actions::purge_issue::{self, Progress};
use crate::models::IssueId;

/// Deletes the rows of a deleted issue in small steps, then the issue row. A run stops after `BUDGET`
/// and queues the next run, so the alerts in the queue do not wait for a big issue.
#[derive(Queueable)]
pub struct PurgeIssue {
    pub issue_id: IssueId,
}

impl PurgeIssue {
    pub const BUDGET: Duration = Duration::from_secs(5);
}

#[job(name = "mothtrap.issues.purge", tries = 3, timeout = 5.minutes())]
impl PurgeIssue {
    pub async fn handle(self) -> laravel::Result<()> {
        let progress = purge_issue::purge(self.issue_id, purge_issue::STEP, Self::BUDGET).await?;

        if progress == Progress::More {
            PurgeIssue {
                issue_id: self.issue_id,
            }
            .dispatch()
            .await?;
        } else {
            prune_events::checkpoint_sqlite_wal().await;
        }

        Ok(())
    }
}
