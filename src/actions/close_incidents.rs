//! Sends the waiting closes of the table `alert_incident_closes` to PagerDuty, the oldest first.
//! `actions::alert_incidents` adds them.
//!
//! **The alerts.** The worker runs one job at a time, so an alert waits for each job before it. A run
//! starts no request after [`BUDGET`], and a request has at most [`REQUEST_TIMEOUT`]. If closes are left,
//! the next run goes behind the waiting alerts. The queue has at most one run, however many issues a
//! person resolves.
//!
//! **The limit of PagerDuty.** An integration key takes about 120 events in a minute. The closes of a
//! key use at most one half of them (see [`PER_MINUTE`]), so an alert has room.
//!
//! **A failure.** A row goes away only after PagerDuty takes its close. If PagerDuty limits the rate, has
//! a problem or does not answer, the closes of that integration key stop until the next minute. The
//! other channels continue, because the channels take turns. A refused event (HTTP 400) and
//! [`GIVE_UP_HOURS`] of failures remove the row and write the cause to the channel. The time starts at
//! the first failure, and a success starts it again. So a stop of the server removes no close.
//!
//! **A paused channel** also closes its incidents, because a close notifies nobody.
//!
//! **The start.** A change of the state starts a run after its commit. The schedule starts a run each
//! minute when a close waits, so a lost start or a lost job repairs itself.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::civil;
use laravel::{cache, db};

use crate::alerts::deliver::{self, CloseResult};
use crate::alerts::senders::SendError;
use crate::alerts::senders::pagerduty::{self, Failure};
use crate::jobs::CloseIncidents;
use crate::models::NotificationChannel;
use crate::support::utc;

/// The time in which a run starts requests.
pub const BUDGET: Duration = Duration::from_secs(3);

/// The time of one close, with its DNS check. A second close of an incident does nothing, so a close
/// that PagerDuty took too late can go out again.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// The closes of one integration key: at most this count at once, and this count for each minute. So
/// each minute has at most two times this count.
pub const PER_MINUTE: u32 = 30;

/// Mothtrap stops to try a close after this time of failures.
pub const GIVE_UP_HOURS: i64 = 24;

/// The wait after a failure. It is shorter than a minute, so the next run of the schedule tries again.
const PAUSE_SECONDS: i64 = 50;

/// Only one run sends at a time. The lock outlives the longest run.
const LOCK: &str = "mothtrap:incident-closes";
const LOCK_SECONDS: i64 = 60;

/// The cache has this key while a run waits in the queue. If the queue loses the job, the key expires.
const QUEUED: &str = "mothtrap:incident-closes:queued";
const QUEUED_SECONDS: i64 = 60;

/// The result of one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// No close can go out now. The schedule starts the next run if a close waits.
    Done,
    /// The run used its time. Run it again.
    More,
}

#[derive(Debug, db::FromRow)]
struct Close {
    id: i64,
    dedup_key: String,
    failed_at: Option<civil::DateTime>,
}

/// Queues a run, if none waits in the queue. Call it after the commit that adds a close. A failure only
/// logs, because the change of the caller is complete and the schedule starts the run again.
pub async fn start() {
    if let Err(error) = queue_run().await {
        tracing::warn!(
            error = %format_args!("{error:#}"),
            "The close of the PagerDuty incidents did not start. The schedule starts it in the next minute."
        );
    }
}

async fn queue_run() -> laravel::Result<()> {
    if !cache::add(QUEUED, true, QUEUED_SECONDS.seconds()).await? {
        return Ok(());
    }

    if let Err(error) = (CloseIncidents {}).dispatch().await {
        cache::forget(QUEUED).await?;

        return Err(error);
    }

    Ok(())
}

/// Queues a run when a close waits. The schedule calls it each minute.
pub async fn start_waiting() -> laravel::Result<()> {
    if db::table("alert_incident_closes").exists().await? {
        start().await;
    }

    Ok(())
}

/// Sends the waiting closes until no close can go out or the time is over.
pub async fn run() -> laravel::Result<Progress> {
    // Before the first read. A close that commits after this line queues the next run.
    cache::forget(QUEUED).await?;

    let lock = cache::lock(LOCK, LOCK_SECONDS.seconds())?;
    if !lock.acquire().await? {
        return Ok(Progress::Done);
    }

    let result = take_turns().await;
    lock.release().await?;

    result
}

/// Sends one close of each channel in turn.
async fn take_turns() -> laravel::Result<Progress> {
    let start = Instant::now();
    let mut turns = waiting_channels().await?;

    while let Some(mut channel) = turns.pop_front() {
        if start.elapsed() >= BUDGET {
            return Ok(Progress::More);
        }
        if close_next(&mut channel).await? {
            turns.push_back(channel);
        }
    }

    Ok(Progress::Done)
}

/// The channels with a waiting close. The channel with the oldest close is the first.
async fn waiting_channels() -> laravel::Result<VecDeque<NotificationChannel>> {
    let ids = db::query!(
        "SELECT notification_channel_id FROM alert_incident_closes GROUP BY notification_channel_id ORDER BY MIN(id)"
    )
    .select_as::<i64>()
    .await?;
    let mut channels = VecDeque::with_capacity(ids.len());

    for id in ids {
        match NotificationChannel::find(id).await {
            Ok(channel) => channels.extend(channel),
            // For example a config that another `APP_KEY` encrypted. The other channels continue.
            Err(error) => tracing::error!(
                channel = id,
                error = %format_args!("{error:#}"),
                "Mothtrap could not read a PagerDuty channel. Its incidents stay open."
            ),
        }
    }

    Ok(channels)
}

/// Sends the oldest close of the channel. Returns whether the channel can send one more in this run.
async fn close_next(channel: &mut NotificationChannel) -> laravel::Result<bool> {
    let key = pagerduty::key_name(&channel.config);
    let pause = format!("mothtrap:incident-closes:pause:{key}");
    if cache::has(&pause).await? {
        return Ok(false);
    }

    let channel_id = channel.id;
    let next = db::query!(
        "SELECT id, dedup_key, failed_at FROM alert_incident_closes WHERE notification_channel_id = {channel_id} ORDER BY id LIMIT 1"
    )
    .select_one_as::<Close>()
    .await?;
    let Some(close) = next else {
        return Ok(false);
    };

    let limit = format!("mothtrap:incident-closes:{key}");
    if rate_limit::attempt(&limit, Limit::per_minute(PER_MINUTE))
        .await?
        .is_err()
    {
        return Ok(false);
    }

    let sent = tokio::time::timeout(REQUEST_TIMEOUT, pagerduty::resolve(channel, &close.dedup_key))
        .await
        .unwrap_or(Err(SendError::PagerDuty(Failure::Connection)));

    // The text goes to the channel before the row goes away, so no close goes away with no text.
    match sent {
        Ok(()) => {
            deliver::save_close(channel, CloseResult::Sent).await?;
            remove(close.id).await?;
            // A failure marks all the waiting rows of the channel, so this row shows if a mark is left.
            if close.failed_at.is_some() {
                end_failures(channel_id).await?;
            }

            Ok(true)
        }
        Err(error) if error.is_permanent() => {
            tracing::warn!(channel = channel_id, "PagerDuty refused the close of an incident.");
            deliver::save_close(channel, CloseResult::Lost(&error)).await?;
            remove(close.id).await?;

            Ok(true)
        }
        Err(error) => {
            cache::put(&pause, true, PAUSE_SECONDS.seconds()).await?;
            keep_or_give_up(channel, &error).await?;

            Ok(false)
        }
    }
}

async fn remove(id: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM alert_incident_closes WHERE id = {id}")
        .delete()
        .await?;

    Ok(())
}

/// Clears the start of the failures of the channel, because PagerDuty works again.
async fn end_failures(channel_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE alert_incident_closes SET failed_at = NULL \
         WHERE notification_channel_id = {channel_id} AND failed_at IS NOT NULL"
    )
    .update()
    .await?;

    Ok(())
}

/// Marks the start of the failures on each waiting close of the channel, because the whole channel fails.
/// Removes the closes whose failures started more than [`GIVE_UP_HOURS`] ago.
async fn keep_or_give_up(channel: &mut NotificationChannel, error: &SendError) -> laravel::Result<()> {
    let channel_id = channel.id;
    let now = utc::now();
    db::query!(
        "UPDATE alert_incident_closes SET failed_at = {now} \
         WHERE notification_channel_id = {channel_id} AND failed_at IS NULL"
    )
    .update()
    .await?;

    let before = utc::civil(laravel::now().timestamp() - GIVE_UP_HOURS.hours());
    let is_old = db::query!(
        "SELECT 1 FROM alert_incident_closes WHERE notification_channel_id = {channel_id} AND failed_at < {before} LIMIT 1"
    )
    .select_one()
    .await?
    .is_some();
    if !is_old {
        return deliver::save_close(channel, CloseResult::Waits(error)).await;
    }

    deliver::save_close(channel, CloseResult::Lost(error)).await?;
    let lost = db::query!(
        "DELETE FROM alert_incident_closes WHERE notification_channel_id = {channel_id} AND failed_at < {before}"
    )
    .delete()
    .await?;
    tracing::warn!(
        channel = channel_id,
        lost,
        "Mothtrap could not close PagerDuty incidents for 24 hours and stopped."
    );

    Ok(())
}
