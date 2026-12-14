use laravel::console::{Console, command};

use crate::services::instance_setup;

/// Print the URL of the setup page that creates the owner account.
#[command("rustybar:setup-url")]
async fn setup_url(
    /// Make a new setup token first. Each old setup URL stops working.
    #[arg(long)]
    rotate: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if rotate {
        instance_setup::rotate()?;
    }

    if !instance_setup::is_needed().await? {
        console.line("An account already exists. The setup page is closed.");

        return Ok(());
    }

    console.line(instance_setup::url()?);

    Ok(())
}
