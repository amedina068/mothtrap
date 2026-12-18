//! The console commands, and the schedule that the s6 service `mothtrap-scheduler` runs with
//! `schedule:work`.

mod alerts_dispatch;
mod demo;
mod demo_data;
mod doctor;
pub mod e2e;
pub mod envelope;
mod install;
mod mcp_connect;
mod mcp_start;
mod openapi;
pub mod projects;
mod prune;
mod setup_url;
mod status;
pub mod tokens;
mod unmute;
mod users;

use laravel::schedule::{self, Schedule};

use crate::jobs::record_queue_heartbeat::RecordQueueHeartbeat;
use crate::services::heartbeats;

/// The Mothtrap jobs. The database cache needs no prune job: the framework removes its expired
/// rows about once an hour.
#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .command("events:prune")
        .daily_at("03:15")
        .without_overlapping()
        .on_one_runner();
    schedule.command("issues:unmute").every_minute().without_overlapping();

    // The heartbeats of status and doctor. The scheduler writes its own beat,
    // and a queue worker writes the queue beat.
    schedule
        .call(scheduler_heartbeat)
        .name("mothtrap:scheduler-heartbeat")
        .every_minute();
    schedule
        .job(RecordQueueHeartbeat)
        .name("mothtrap:queue-heartbeat")
        .every_minute();
}

/// Writes the beat of the scheduler.
pub async fn scheduler_heartbeat() -> laravel::Result<()> {
    heartbeats::beat(heartbeats::SCHEDULER).await
}
