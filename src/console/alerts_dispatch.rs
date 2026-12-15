use std::time::Duration;

use laravel::console::{Console, command};

use crate::alerts::dispatcher::{self, BATCH, DispatchResult};
use crate::console::envelope;

const NAME: &str = "rustybar:alerts:dispatch";

/// Match the new issue signals to the alert rules and queue the notifications.
///
/// The Docker image runs it as the s6 service `rustybar-alerts` with `--loop`.
#[command("rustybar:alerts:dispatch", long_running)]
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

    let sleep = Duration::from_secs_f64(sleep.max(0.1));
    let stop_at = tokio::time::Instant::now() + Duration::from_secs(max_time.max(1));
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
