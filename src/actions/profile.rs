//! The changes of the Profile page.

use laravel::model::update;
use laravel::time::Timestamp;

use crate::models::User;

/// Saves a new name.
pub async fn change_name(user: &mut User, name: String) -> laravel::Result<()> {
    update!(user { name: name }).await?;

    Ok(())
}

/// Saves a new name and a new email address. The new address is not verified.
pub async fn change_name_and_email(user: &mut User, name: String, email: String) -> laravel::Result<()> {
    update!(user {
        name: name,
        email: email,
        email_verified_at: None::<Timestamp>
    })
    .await?;

    Ok(())
}
