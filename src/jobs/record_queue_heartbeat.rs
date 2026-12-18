//! Proves that a queue worker runs. The scheduler dispatches this job each minute, and
//! `status` reads the time that it writes.

use laravel::queue::{Queueable, job};

use crate::services::heartbeats::{self, QUEUE};

#[derive(Queueable)]
pub struct RecordQueueHeartbeat;

/// The job name is stored in each queued job, so it keeps the name of v0.4.0. A job that waits in
/// the queue during the upgrade still runs.
#[job(name = "rustybar.queue.heartbeat", tries = 1)]
impl RecordQueueHeartbeat {
    async fn handle(self) -> laravel::Result<()> {
        heartbeats::beat(QUEUE).await
    }
}
