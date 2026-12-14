use laravel::console::{Console, command};
use serde_json::json;

use crate::console::envelope::Output;
use crate::services::instance_setup;

/// Print the URL of the setup page that creates the owner account.
#[command("rustybar:setup-url")]
async fn setup_url(
    /// Make a new setup token first. Each old setup URL stops working.
    #[arg(long)]
    rotate: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:setup-url", json);

    if rotate {
        instance_setup::rotate()?;
    }

    if !instance_setup::is_needed().await? {
        // The ready service reads the one line of stdout, so the closed message stays there.
        output.line("An account already exists. The setup page is closed.");

        return output.ok(&json!({ "setup_needed": false, "url": null }));
    }

    let url = instance_setup::url()?;
    output.line(&url);

    output.ok(&json!({ "setup_needed": true, "url": url }))
}
