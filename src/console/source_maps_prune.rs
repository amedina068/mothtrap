use laravel::console::{Console, command};

use crate::actions::source_maps;
use crate::console::envelope;

/// Remove the source maps that no event used in the retention days of their project, and the files on disk that no map names.
#[command("source-maps:prune")]
pub async fn prune(
    /// Count the maps and the files, and remove nothing.
    #[arg(long)]
    dry_run: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let pruned = source_maps::prune(dry_run).await?;

    if json {
        return envelope::write_ok(console, "source-maps:prune", &pruned);
    }

    let verb = if dry_run { "Would remove" } else { "Removed" };
    console.info(format!(
        "{verb} {} source maps and {} files ({} bytes).",
        pruned.maps, pruned.files, pruned.bytes
    ));

    Ok(())
}
