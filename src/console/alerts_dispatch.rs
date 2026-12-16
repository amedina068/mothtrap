use std::time::Duration;

use laravel::console::{Console, command};

use crate::alerts::dispatcher::{self, BATCH, DispatchResult};
use crate::console::envelope;

const NAME: &str = "alerts:dispatch";

/// The shortest and the longest wait of `--sleep`.
const MIN_SLEEP: Duration = Duration::from_millis(100);
const MAX_SLEEP: Duration = Duration::from_secs(3600);

/// Match the new issue signals to the alert rules and queue the notifications.
///
/// The Docker image runs it as the s6 service `rustybar-alerts` with `--loop`.
#[command("alerts:dispatch", long_running)]
pub async fn alerts_dispatch(
    /// Run again and again until --max-time.
    #[arg(long = "loop")]
    run_loop: bool,
    /// The seconds to wait when no signal waits (with --loop).
    #[arg(long, default_value_t = 2.0)]
    sleep: f64,
    /// Stop the loop after this many seconds, so s6 starts a new process.
    #[arg(long, default_value_t = 3600)]
    max_time: u64,
    /// The maximum signals for each pass.
    #[arg(long, default_value_t = BATCH)]
    limit: usize,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let limit = limit.max(1);

    if !run_loop {
        let result = dispatcher::run(limit).await?;

        if json {
            return envelope::write_ok(console, NAME, &result);
        }

        console.info(format!(
            "Read {} signals. Queued {} notifications.",
            result.signals, result.notifications
        ));

        return Ok(());
    }

    let sleep = sleep_duration(sleep);
    let stop_at = deadline(tokio::time::Instant::now(), max_time);
    let shutdown = console.trap_shutdown()?;
    let mut totals = DispatchResult::default();

    // A stop signal ends the loop after the current pass, so a pass never stops half done.
    while tokio::time::Instant::now() < stop_at && !shutdown.is_requested() {
        let result = dispatcher::run(limit).await?;
        totals.add(result);

        // A full batch means that more signals wait.
        if result.signals < limit as u64 {
            let rest = stop_at.saturating_duration_since(tokio::time::Instant::now());

            tokio::select! {
                () = tokio::time::sleep(sleep.min(rest)) => {}
                () = shutdown.wait() => {}
            }
        }
    }

    if json {
        envelope::write_ok(console, NAME, &totals)?;
    }

    Ok(())
}

/// The wait of `--sleep`, from 0.1 seconds to 1 hour. A value that is not a number gets the
/// shortest wait.
fn sleep_duration(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds)
        .unwrap_or(if seconds > 0.0 { MAX_SLEEP } else { MIN_SLEEP })
        .clamp(MIN_SLEEP, MAX_SLEEP)
}

/// The end of the loop, `max_time` seconds (at least 1) after `now`. A time that the clock cannot
/// hold gives the latest time that it can hold, so the loop runs until a stop signal.
fn deadline(now: tokio::time::Instant, max_time: u64) -> tokio::time::Instant {
    let mut length = Duration::from_secs(max_time.max(1));

    loop {
        if let Some(stop_at) = now.checked_add(length) {
            return stop_at;
        }

        length /= 2;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{MAX_SLEEP, MIN_SLEEP, deadline, sleep_duration};

    #[test]
    fn the_sleep_value_is_clamped_and_never_panics() {
        assert_eq!(sleep_duration(2.0), Duration::from_secs(2));
        assert_eq!(sleep_duration(0.0), MIN_SLEEP);
        assert_eq!(sleep_duration(-5.0), MIN_SLEEP);
        assert_eq!(sleep_duration(f64::NAN), MIN_SLEEP);
        assert_eq!(sleep_duration(f64::INFINITY), MAX_SLEEP);
        assert_eq!(sleep_duration(f64::NEG_INFINITY), MIN_SLEEP);
        assert_eq!(sleep_duration(1e300), MAX_SLEEP);
    }

    #[test]
    fn a_huge_max_time_does_not_panic() {
        let now = tokio::time::Instant::now();

        assert_eq!(deadline(now, 0), now + Duration::from_secs(1));
        assert_eq!(deadline(now, 60), now + Duration::from_secs(60));
        assert!(deadline(now, u64::MAX) > now + Duration::from_secs(3600 * 24 * 365));
    }
}
