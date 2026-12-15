use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

/// Local development data. A new instance has no user, so it opens the setup page. Run
/// `laravel db:seed` only when you want a user without the setup page.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;

    Ok(())
}
