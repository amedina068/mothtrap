use laravel::queue::{Queueable, job};

use crate::actions::close_incidents::{self, Progress};

/// Sends the waiting closes to PagerDuty for some seconds, then queues the next run behind the waiting
/// alerts. `actions::close_incidents` gives the rules. The job has one try, because the schedule starts
/// the next run.
#[derive(Queueable)]
pub struct CloseIncidents {}

#[job(name = "mothtrap.alerts.close_incidents", tries = 1, timeout = 60.seconds())]
impl CloseIncidents {
    async fn handle(self) -> laravel::Result<()> {
        if close_incidents::run().await? == Progress::More {
            close_incidents::start().await;
        }

        Ok(())
    }
}
