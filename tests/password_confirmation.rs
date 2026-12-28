//! The port of `tests/Feature/Auth/PasswordConfirmationTest.php`, with the rules C1 and C2 of
//! INVENTORY 5.6 and the safe intended URL.

use app::models::User;
use laravel::testing::prelude::*;

const PAGE: &str = "/user/confirm-password?return=%2Fsettings%2Fsecurity";

#[laravel::test]
async fn the_confirm_password_page_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/user/confirm-password")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ConfirmPassword");

    Ok(())
}

#[laravel::test]
async fn the_confirmation_needs_a_login(app: Application) -> laravel::Result<()> {
    app.get("/user/confirm-password").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn a_protected_page_goes_to_the_confirmation_and_back(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let guarded = app.get("/settings/security").acting_as(&user).await;
    guarded.assert_redirect_to(PAGE);
    app.get(PAGE)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("returnTo", "/settings/security");

    // The form carries the page, so the session does not need it. A parallel request saves the
    // session at its end, and can remove a value.
    app.post("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "password"), ("return", "/settings/security")])
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_missing("url.intended");

    Ok(())
}

/// The confirmation does not run a button that sent the person here, so the page says to click it
/// again, and the page after it says that nothing changed yet. A page that opens after the
/// confirmation needs no such text.
#[laravel::test]
async fn the_page_knows_if_an_action_waits(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let page = app.get("/settings/security").acting_as(&user).await;
    let action = app
        .post("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .from("/settings/security")
        .await;

    let interrupted = format!("{PAGE}&interrupted=1");

    for (guarded, url, is_interrupted) in [(page, PAGE, false), (action, interrupted.as_str(), true)] {
        guarded.assert_redirect_to(url);
        app.get(url)
            .acting_as(&user)
            .await
            .assert_inertia()
            .equals("interrupted", is_interrupted)
            .equals("returnTo", "/settings/security");
    }

    let confirmed = app
        .post("/user/confirm-password")
        .acting_as(&user)
        .form([
            ("password", "password"),
            ("return", "/settings/security"),
            ("interrupted", "1"),
        ])
        .await;
    app.get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&confirmed)
        .await
        .assert_inertia()
        .flash("toast.type", "info")
        .flash("toast.message", "Nothing changed yet. Do the action again.");

    Ok(())
}

#[laravel::test]
async fn an_unsafe_return_page_is_dropped(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for unsafe_url in [
        "//evil.example/a",
        "https://evil.example/a",
        "/\\evil.example",
        "javascript:alert(1)",
        "http://localhost.evil.example/a",
        "/a\nb",
    ] {
        let query: String = form_urlencoded::byte_serialize(unsafe_url.as_bytes()).collect();
        app.get(format!("/user/confirm-password?return={query}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .equals("returnTo", json!(null));
        app.post("/user/confirm-password")
            .acting_as(&user)
            .form([("password", "password"), ("return", unsafe_url)])
            .await
            .assert_redirect_to("/dashboard");
    }

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_is_an_error(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .from("/user/confirm-password")
        .form([("password", "wrong"), ("return", "/settings/security")])
        .await
        .assert_invalid_messages(&[("password", "The provided password was incorrect.")])
        .assert_session_missing("auth.password_confirmed_at");

    Ok(())
}

#[laravel::test]
async fn a_json_confirmation_answers_201(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .json(json!({ "password": "password" }))
        .await
        .assert_status(201);

    Ok(())
}

#[laravel::test]
async fn the_status_route_says_if_the_confirmation_is_recent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let now = laravel::now().timestamp().as_second();

    app.get("/user/confirmed-password-status")
        .acting_as(&user)
        .await
        .assert_json(json!({ "confirmed": false }));
    app.get("/user/confirmed-password-status")
        .acting_as(&user)
        .with_session(json!({ "auth.password_confirmed_at": now }))
        .await
        .assert_json(json!({ "confirmed": true }));

    Ok(())
}

#[laravel::test]
async fn a_confirmation_lasts_three_hours(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let now = laravel::now().timestamp().as_second();

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(json!({ "auth.password_confirmed_at": now - 10_799 }))
        .await
        .assert_ok();
    app.get("/settings/security")
        .acting_as(&user)
        .with_session(json!({ "auth.password_confirmed_at": now - 10_800 }))
        .await
        .assert_redirect_to(PAGE);

    // A time in the future does not count.
    app.get("/settings/security")
        .acting_as(&user)
        .with_session(json!({ "auth.password_confirmed_at": now + 60 }))
        .await
        .assert_redirect_to(PAGE);

    Ok(())
}

#[laravel::test]
async fn a_json_request_without_a_confirmation_gets_423(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/user/two-factor-qr-code")
        .acting_as(&user)
        .header("accept", "application/json")
        .await
        .assert_status(423)
        .assert_json(json!({ "message": "Password confirmation required." }));

    Ok(())
}

#[laravel::test]
async fn the_confirmation_is_throttled(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..6 {
        app.post("/user/confirm-password")
            .acting_as(&user)
            .from("/user/confirm-password")
            .form([("password", "wrong-password")])
            .await
            .assert_invalid(&["password"]);
    }

    app.post("/user/confirm-password")
        .acting_as(&user)
        .from("/user/confirm-password")
        .form([("password", "password")])
        .await
        .assert_invalid_messages(&[("password", "Too many password attempts. Please try again in")])
        .assert_redirect_to("/user/confirm-password");

    Ok(())
}
