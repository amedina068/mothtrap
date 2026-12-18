use laravel::console::{Console, command};
use laravel::db::{self, col};
use serde_json::json;

use crate::console::envelope;
use crate::support::utc;

/// The days that `github_webhook_deliveries` keeps a delivery id.
pub const DELIVERY_DAYS: i64 = 7;

/// Delete the GitHub webhook deliveries that are older than 7 days.
#[command("integrations:prune")]
pub async fn prune(
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let before = utc::civil(laravel::now().timestamp() - laravel::time::SignedDuration::from_hours(24 * DELIVERY_DAYS));
    let deleted = db::table("github_webhook_deliveries")
        .filter(col("received_at").lt(before))
        .delete()
        .await?;

    if json {
        return envelope::write_ok(console, "integrations:prune", &json!({ "deleted_deliveries": deleted }));
    }

    console.info(format!("Deleted {deleted} GitHub webhook deliveries."));

    Ok(())
}
