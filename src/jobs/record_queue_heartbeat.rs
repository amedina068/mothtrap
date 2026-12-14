//! Proves that a queue worker runs. The scheduler dispatches this job each minute, and
//! `rustybar:status` reads the time that it writes.

use laravel::queue::{Queueable, job};

use crate::services::heartbeats::{self, QUEUE};

#[derive(Queueable)]
pub struct RecordQueueHeartbeat;

#[job(name = "rustybar.queue.heartbeat", tries = 1)]
impl RecordQueueHeartbeat {
    async fn handle(self) -> laravel::Result<()> {
        heartbeats::beat(QUEUE).await
    }
}
