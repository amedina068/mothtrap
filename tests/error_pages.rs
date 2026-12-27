//! The HTML error pages of the PHP app, with the security headers of the web pages, and one JSON
//! 404 body that never names a model (N10). Port of `NotFoundBodyTest.php`.

use app::models::User;
use laravel::testing::prelude::*;

const NOT_FOUND_BODY: &str = "We cannot find this page.";

/// The app in production mode (no debug page), with probe routes in the `web` group.
fn production_like() -> Application {
    app::testing::configure()
        .with_env("APP_DEBUG", "false")
        .with_routing(|routing, _| {
            routing.web(probes);
        })
        .create()
}

fn probes(route: &mut Router) {
    route.get("/_test/abort/{status}", async |Params(status): Params<u16>| {
        laravel::abort(status)
    });
    route.get("/_test/fail", async || -> laravel::Result<String> {
        Err(laravel::Error::msg("the secret internal message"))
    });
    route.get("/_test/missing-model", async || {
        laravel::abort_with(404, "No query results for model [App\\Models\\Project] 7")
    });
}

#[laravel::test(app = production_like)]
async fn the_html_404_page_has_the_php_text_and_the_headers(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/projects/999999/issues")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_see("We cannot find this page")
        .assert_see("The page does not exist, or the link is not correct.")
        .assert_see("Error 404")
        .assert_dont_see_html("App\\Models")
        .assert_header("x-frame-options", "DENY")
        .assert_header_present("content-security-policy");

    Ok(())
}

#[laravel::test(app = production_like)]
async fn a_missing_issue_links_to_the_issues(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/projects/999999/issues/7")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_see("We cannot find this page")
        .assert_see_html(r#"href="/projects/999999/issues">Go to issues</a>"#)
        .assert_see_html(r#"href="/">Go to projects</a>"#)
        .assert_header("x-frame-options", "DENY")
        .assert_header_present("content-security-policy");

    for path in ["/projects/999999/issues", "/projects/999999/issues/abc", "/nothing"] {
        app.get(path)
            .acting_as(&user)
            .await
            .assert_not_found()
            .assert_see("Go to projects")
            .assert_dont_see("Go to issues");
    }

    Ok(())
}

/// The error pages show the mark of the product, not a letter.
#[laravel::test(app = production_like)]
async fn the_error_pages_have_the_logo(app: Application) {
    app.get("/_test/abort/404")
        .await
        .assert_see_html(r#"<svg viewBox="0 0 32 32""#)
        .assert_dont_see_html(r#"aria-hidden="true">r</span>"#);
}

#[laravel::test(app = production_like)]
async fn a_server_error_shows_the_php_page_and_hides_the_message(app: Application) {
    app.get("/_test/fail")
        .await
        .assert_status(500)
        .assert_see("The server had an error")
        .assert_see("docker logs mothtrap")
        .assert_dont_see("the secret internal message")
        .assert_header("x-frame-options", "DENY")
        .assert_header("x-content-type-options", "nosniff");
}

#[laravel::test(app = production_like)]
async fn each_status_has_its_page(app: Application) {
    for (status, title) in [
        (400, "The request is not correct"),
        (401, "Log in to see this page"),
        (403, "You do not have access to this page"),
        (404, "We cannot find this page"),
        (419, "This page expired"),
        (429, "Too many requests"),
        (500, "The server had an error"),
        (503, "Mothtrap is not available now"),
    ] {
        app.get(format!("/_test/abort/{status}"))
            .await
            .assert_status(status)
            .assert_see(&format!("<title>{status} · {title} · Mothtrap</title>"))
            .assert_see(&format!("<h1>{title}</h1>"))
            .assert_header("x-frame-options", "DENY");
    }
}

#[laravel::test]
async fn a_csrf_failure_answers_419_with_the_expired_page(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.post("/login")
        .header("sec-fetch-site", "cross-site")
        .form([("email", "taylor@example.com"), ("password", "secret")])
        .await
        .assert_status(419)
        .assert_see("This page expired")
        .assert_header("x-frame-options", "DENY");

    Ok(())
}

#[laravel::test(app = production_like)]
async fn the_web_routes_give_one_json_404_body(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for uri in ["/projects/999999/issues", "/_test/abort/404", "/_test/missing-model"] {
        app.get(uri)
            .acting_as(&user)
            .header("accept", "application/json")
            .await
            .assert_not_found()
            .assert_exact_json(json!({ "message": NOT_FOUND_BODY }));
    }

    Ok(())
}

#[laravel::test]
async fn the_api_gives_one_json_404_body(app: Application) -> laravel::Result<()> {
    // The API checks the token first, so a missing record needs a valid token to reach the 404.
    let user = User::factory().create().await?;
    let token = app::services::api_tokens::create_token(
        &user,
        "agent",
        &["projects:read".to_owned(), "issues:read".to_owned()],
        None,
    )
    .await?
    .expect("a valid token request")
    .plain_text;

    for uri in ["/api/unknown", "/api/v1/projects/7", "/api/v1/issues/7"] {
        app.get(uri)
            .header("accept", "application/json")
            .token(&token)
            .await
            .assert_not_found()
            .assert_exact_json(json!({ "message": NOT_FOUND_BODY }));
    }

    // An API client that does not ask for JSON gets JSON too.
    app.get("/api/unknown")
        .await
        .assert_not_found()
        .assert_exact_json(json!({ "message": NOT_FOUND_BODY }));

    Ok(())
}
