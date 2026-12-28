//! Closes one incident in PagerDuty. A change of the state of an issue queues it (see
//! `actions::alert_incidents`).

use std::time::Duration;

use laravel::queue::{Attempt, Queueable, job};

use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::models::NotificationChannel;

#[derive(Queueable)]
pub struct ResolveIncident {
    pub channel_id: i64,
    pub dedup_key: String,
}

/// Eight tries in about 3 hours. An alert can come again, but a close comes one time only, so it must
/// outlive an outage of PagerDuty.
#[job(
    name = "mothtrap.alerts.resolve_incident",
    tries = 8,
    backoff = [10.seconds(), 60.seconds(), 5.minutes(), 15.minutes(), 1.hours()],
    timeout = 60.seconds(),
)]
impl ResolveIncident {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        // A deleted channel has no integration key, so its incidents stay open in PagerDuty. A paused
        // channel still closes its incidents, because a close notifies nobody.
        let Some(mut channel) = NotificationChannel::find(self.channel_id).await? else {
            return Ok(());
        };

        match deliver::resolve(&mut channel, &self.dedup_key).await? {
            Ok(()) => Ok(()),
            Err(failure) if failure.permanent => {
                attempt.fail(failure);

                Ok(())
            }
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
