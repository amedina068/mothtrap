use laravel::queue::{Queueable, job};

use crate::actions::delete_project::{self, Progress};
use crate::models::ProjectId;

/// Deletes the rows of a deleted project in batches, then the project row. A run stops after
/// `MAX_BATCHES` batches and queues the next run, so one job never holds the worker for long.
#[derive(Queueable)]
pub struct PurgeProject {
    pub project_id: ProjectId,
}

impl PurgeProject {
    pub const BATCH_SIZE: i64 = 5_000;

    pub const MAX_BATCHES: usize = 100;
}

/// The job name is stored in each queued job, so it keeps the name of v0.4.0. A job that waits in
/// the queue during the upgrade still runs.
#[job(name = "rustybar::purge_project", tries = 3, timeout = 5.minutes())]
impl PurgeProject {
    pub async fn handle(self) -> laravel::Result<()> {
        let progress = delete_project::purge_rows(self.project_id, Self::BATCH_SIZE, Self::MAX_BATCHES).await?;

        if progress == Progress::More {
            PurgeProject {
                project_id: self.project_id,
            }
            .dispatch()
            .await?;
        }

        Ok(())
    }
}
