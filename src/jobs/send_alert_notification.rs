//! Sends one alert to one channel. The dispatcher queues one job for each channel, so a slow
//! channel does not hold the others.

use std::time::Duration;

use laravel::cache;
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use uuid::Uuid;

use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::alerts::message::AlertMessage;
use crate::models::NotificationChannel;

/// How long a sent alert keeps its claim. The two copies of a job are neighbors in the queue.
const CLAIM_HOURS: i64 = 24;

#[derive(Queueable)]
pub struct SendAlertNotification {
    pub channel_id: i64,
    pub message: AlertMessage,
}

/// Three tries, 10 s, 60 s and 300 s apart. The limits of a mail service and of a webhook
/// are 25 s and 10 s, so a send ends before the 60-second job limit.
///
/// The job name is stored in each queued job, so it keeps the name of v0.4.0. A job that waits in
/// the queue during the upgrade still runs.
#[job(
    name = "rustybar.alerts.send",
    tries = 3,
    backoff = [10.seconds(), 60.seconds(), 300.seconds()],
    timeout = 60.seconds(),
)]
impl SendAlertNotification {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let Some(mut channel) = NotificationChannel::find(self.channel_id).await? else {
            return Ok(());
        };

        if !channel.is_active {
            return Ok(());
        }

        let claim = format!("mothtrap:alert-send:{}:{}", attempt.id(), attempt.number());

        if !claim_send(&claim).await? {
            tracing::warn!("The queue has two copies of one alert. Mothtrap sends it one time.");

            return Ok(());
        }

        let sent = deliver::deliver(&mut channel, &self.message).await;

        // An alert that nobody got keeps no claim, so `queue:retry` can send it.
        if !matches!(sent, Ok(Ok(()))) {
            cache::forget(&claim).await?;
        }

        match sent? {
            Ok(()) => Ok(()),
            // A permanent refusal, such as a mail service with a wrong key, cannot succeed on
            // another try.
            Err(failure) if failure.permanent => {
                attempt.fail(failure);

                Ok(())
            }
            // A rate limit with a wait, such as `retry_after` of Telegram: try again after that
            // wait, not after the fixed backoff. The release counts as one of the three tries.
            Err(ChannelSendFailed {
                retry_after: Some(seconds),
                ..
            }) => {
                attempt.release(Duration::from_secs(seconds));

                Ok(())
            }
            Err(failure) => Err(failure.into()),
        }
    }
}

/// Takes the right to send an alert. `false` when another copy of the job has it.
///
/// When Postgres loses the connection, the framework runs a write again. If the first write is
/// already in the database, the queue then has two rows with one job id. The claim has the same
/// risk, so it holds a value of its own: a claim that is already there with this value is ours.
async fn claim_send(claim: &str) -> laravel::Result<bool> {
    let owner = Uuid::new_v4().to_string();

    if cache::add(claim, &owner, CLAIM_HOURS.hours()).await? {
        return Ok(true);
    }

    Ok(cache::get::<String>(claim).await?.is_none_or(|holder| holder == owner))
}
