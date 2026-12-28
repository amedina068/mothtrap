//! The console commands, and the schedule that the s6 service `mothtrap-scheduler` runs with
//! `schedule:work`.

mod alerts_dispatch;
mod demo;
mod demo_data;
mod doctor;
pub mod e2e;
mod e2e_github;
pub mod envelope;
mod install;
mod integrations_prune;
mod mcp_connect;
mod mcp_start;
mod openapi;
pub mod projects;
mod prune;
mod setup_url;
mod source_maps_prune;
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
    // Does nothing when the events of before an upgrade are in the search.
    schedule
        .call(queue_search_index)
        .name("mothtrap:search-index")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    schedule
        .command("integrations:prune")
        .daily_at("03:30")
        .without_overlapping()
        .on_one_runner();
    schedule
        .command("source-maps:prune")
        .daily_at("03:45")
        .without_overlapping()
        .on_one_runner();
    // After the prunes, so the statistics show the database that stays.
    schedule
        .call(optimize_database)
        .name("mothtrap:database-optimize")
        .daily_at("04:00")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(prune_device_authorizations)
        .name("mothtrap:device-authorizations-prune")
        .hourly()
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_release_commits)
        .name("mothtrap:github-release-commits")
        .every_five_minutes()
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_deploy_scans)
        .name("mothtrap:github-deploy-scans")
        .every_minute()
        .without_overlapping()
        .on_one_runner();

    // Does nothing when no close of a PagerDuty incident waits.
    schedule
        .call(start_waiting_closes)
        .name("mothtrap:incident-closes")
        .every_minute()
        .without_overlapping()
        .on_one_runner();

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

/// Queues the job that adds the old events to the issue search, when some are left.
pub async fn queue_search_index() -> laravel::Result<()> {
    crate::jobs::queue_search_index().await
}

/// Updates the statistics of the SQLite query planner.
pub async fn optimize_database() -> laravel::Result<()> {
    crate::actions::optimize_database::optimize_database().await
}

/// Deletes the expired device logins of the client CLI.
pub async fn prune_device_authorizations() -> laravel::Result<()> {
    crate::actions::device_authorizations::prune().await.map(|_| ())
}

/// Queues the jobs that expand the short SHA of a new release with the GitHub App.
pub async fn queue_release_commits() -> laravel::Result<()> {
    crate::jobs::expand_release_commit::queue_recent().await.map(|_| ())
}

/// Queues the deploy scans of resolve by commit for the new deploys with a commit.
pub async fn queue_deploy_scans() -> laravel::Result<()> {
    crate::jobs::scan_release_commits::queue_new().await.map(|_| ())
}

/// Queues the job that closes the PagerDuty incidents, when a close waits.
pub async fn start_waiting_closes() -> laravel::Result<()> {
    crate::actions::close_incidents::start_waiting().await
}

/// Writes the beat of the scheduler.
pub async fn scheduler_heartbeat() -> laravel::Result<()> {
    heartbeats::beat(heartbeats::SCHEDULER).await
}
