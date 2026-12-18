use laravel::queue::{Queueable, job};

use crate::actions::delete_project::{self, Progress};
use crate::models::ProjectId;
use crate::services::source_maps;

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
        } else {
            remove_source_maps(self.project_id).await;
        }

        Ok(())
    }
}

/// Removes the folder of the source maps of the project. The rows went with the project row. A
/// folder that stays goes at the next `source-maps:prune`.
async fn remove_source_maps(project_id: ProjectId) {
    let folder = source_maps::project_folder(project_id);
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, project_id = %project_id, "The source maps of a deleted project stay on disk.");
    }
}
