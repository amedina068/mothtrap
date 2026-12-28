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
///
/// `update!(user { .. })` writes only the columns that differ from the loaded user. The link of the
/// old address can verify the row after the load, so the query here always writes the column.
pub async fn change_name_and_email(user: &mut User, name: String, email: String) -> laravel::Result<()> {
    update!(User::query().filter(User::id.eq(user.id)) {
        name: &name,
        email: &email,
        email_verified_at: None::<Timestamp>
    })
    .await?;

    user.name = name;
    user.email = email;
    user.email_verified_at = None;

    Ok(())
}
