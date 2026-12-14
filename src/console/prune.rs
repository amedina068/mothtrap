use laravel::console::{Console, command};

use crate::actions::prune_events::prune_events;
use crate::console::envelope;

/// Delete the events that are older than the retention days of each project.
#[command("rustybar:prune")]
pub async fn prune(
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let result = prune_events().await?;

    if json {
        return envelope::write_ok(console, "rustybar:prune", &result);
    }

    console.info(format!(
        "Deleted {} events and {} processed signals.",
        result.deleted_events, result.deleted_signals
    ));

    Ok(())
}
