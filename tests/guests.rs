use app::http::middleware::SESSION_ENDED;
use app::models::User;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_guest_goes_to_the_login_page(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.get("/projects")
        .await
        .assert_redirect_to("/login")
        .assert_session_missing("status");
    app.get("/dashboard").await.assert_redirect_to("/login");
    app.get("/").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn a_form_or_an_inertia_visit_of_a_guest_says_that_the_session_ended(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    // A GET visit with an old asset version gets 409 from Inertia first, so these use POST.
    app.post("/logout")
        .header("x-inertia", "true")
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", SESSION_ENDED);

    app.post("/logout")
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", SESSION_ENDED);

    Ok(())
}

#[laravel::test]
async fn a_json_request_of_a_guest_gets_401(app: Application) {
    app.get("/projects")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn an_unknown_page_is_404(app: Application) {
    app.get("/does-not-exist").await.assert_not_found();
}
