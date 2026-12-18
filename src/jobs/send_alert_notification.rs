//! Sends one alert to one channel. The dispatcher queues one job for each channel, so a slow
//! channel does not hold the others.

use laravel::queue::{Attempt, Queueable, job};

use crate::alerts::deliver;
use crate::alerts::message::AlertMessage;
use crate::models::NotificationChannel;

#[derive(Queueable)]
pub struct SendAlertNotification {
    pub channel_id: i64,
    pub message: AlertMessage,
}

/// Three tries, 10 s, 60 s and 300 s apart. The SMTP and webhook limits are 30 s and 10 s, so a
/// send ends before the 60-second job limit and a cancel never cuts a mail after `DATA`.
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

        match deliver::deliver(&mut channel, &self.message).await? {
            Ok(()) => Ok(()),
            // A permanent refusal, such as a 5xx answer of the mail server, cannot succeed on
            // another try.
            Err(failure) if failure.permanent => {
                attempt.fail(failure);

                Ok(())
            }
            Err(failure) => Err(failure.into()),
        }
    }
}
