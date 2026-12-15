use laravel::console::{Console, command};
use serde_json::json;

use crate::actions::unmute_issues::unmute_issues;
use crate::console::envelope;

/// Unmute the issues whose mute ended.
#[command("rustybar:issues:unmute")]
pub async fn unmute(
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let count = unmute_issues().await?;

    if json {
        return envelope::write_ok(console, "rustybar:issues:unmute", &json!({ "unmuted": count }));
    }

    console.info(format!("Unmuted {count} issues."));

    Ok(())
}
