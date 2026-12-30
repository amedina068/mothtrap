//! Sends one alert to one channel. The dispatcher queues one job for each channel, so a slow
//! channel does not hold the others.

use std::time::Duration;

use laravel::cache;
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};

use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::alerts::message::AlertMessage;
use crate::models::NotificationChannel;

/// How long the mark of a sent alert stays. The two copies of a job are neighbors in the queue.
const SENT_MARK_HOURS: i64 = 24;

#[derive(Queueable)]
pub struct SendAlertNotification {
    pub channel_id: i64,
    pub message: AlertMessage,
}

/// Three tries. The second one is 10 s after the first one, and the third one is 60 s later. The
/// limits of a mail service and of a webhook are 25 s and 20 s, so a send ends before the
/// 60-second job limit.
///
/// The job name is stored in each queued job, so it keeps the name of v0.4.0. A job that waits in
/// the queue during the upgrade still runs.
#[job(
    name = "rustybar.alerts.send",
    tries = 3,
    backoff = [10.seconds(), 60.seconds()],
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

        let mark = format!("mothtrap:alert-sent:{}", attempt.id());

        if is_sent(&mark).await {
            tracing::warn!("The queue has two copies of one alert. Mothtrap sends it one time.");

            return Ok(());
        }

        match deliver::deliver(&mut channel, &self.message).await? {
            Ok(()) => {
                mark_sent(&mark).await;

                Ok(())
            }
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

/// Whether another copy of the job sent the alert.
///
/// When Postgres loses the connection, the framework runs a write again. If the first write is
/// already in the database, the queue then has two rows with one job id.
///
/// The mark comes after the send, because a lost alert is worse than a double alert. If the process
/// stops during a send, there is no mark, and `queue:retry` sends the alert. The image runs one
/// worker, so two copies run one after the other. Two workers can send one alert two times.
///
/// A cache that fails does not stop an alert.
async fn is_sent(mark: &str) -> bool {
    match cache::get::<bool>(mark).await {
        Ok(sent) => sent.is_some(),
        Err(error) => {
            tracing::warn!(error = %format_args!("{error:#}"), "The mark of a sent alert could not be read. Mothtrap sends the alert.");

            false
        }
    }
}

/// Marks the alert as sent, for the other copy of the job.
async fn mark_sent(mark: &str) {
    if let Err(error) = cache::put(mark, &true, SENT_MARK_HOURS.hours()).await {
        tracing::warn!(error = %format_args!("{error:#}"), "The mark of a sent alert could not be written. A second copy of the job sends the alert again.");
    }
}
