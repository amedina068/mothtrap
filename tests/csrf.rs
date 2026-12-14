use app::models::User;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_cross_site_form_without_a_token_answers_419(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.post("/login")
        .header("sec-fetch-site", "cross-site")
        .form([("email", "taylor@example.com"), ("password", "secret")])
        .await
        .assert_status(419)
        .assert_header("x-csrf-error", "token-mismatch");

    Ok(())
}
