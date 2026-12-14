//! The one-time login link of the CLI. Ports `tests/Feature/Auth/LoginLinkTwoFactorTest.php` (the
//! two `rustybar:user:password` tests belong to the CLI slice) and the login-link part of
//! `SetupPageTest`, with the rules K2 to K8 of INVENTORY 5.8.

use app::models::User;
use app::services::{login_link, two_factor};
use laravel::model::create;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXP";

const REFUSED: &str =
    "This login link expired or was used. Run php artisan rustybar:install --json on the server to get a new link.";

async fn user_with_two_factor() -> laravel::Result<User> {
    create!(User::factory() {
        two_factor_secret: two_factor::encrypt(SECRET)?,
        two_factor_confirmed_at: laravel::now(),
    })
    .await
}

/// The path and the query of a new link.
async fn link_path(user: &User) -> laravel::Result<String> {
    let url = login_link::create(user).await?;

    Ok(url
        .strip_prefix("http://localhost")
        .expect("the link uses APP_URL")
        .to_owned())
}

fn session_cookie() -> String {
    laravel::config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone()
}

#[laravel::test]
async fn the_link_logs_in_one_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let path = link_path(&user).await?;

    app.get(&path)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    app.get(&path)
        .await
        .assert_redirect_to("/login")
        .assert_invalid_messages(&[("email", REFUSED)])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_link_makes_a_new_session_id(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let before = app.get("/login").await;
    let path = link_path(&user).await?;

    let after = app.get(&path).with_cookies_from(&before).await;
    after.assert_redirect_to("/dashboard");

    assert!(before.cookie(&session_cookie()).is_some());
    assert_ne!(before.cookie(&session_cookie()), after.cookie(&session_cookie()));

    Ok(())
}

#[laravel::test]
async fn the_link_sends_a_user_with_two_factor_to_the_challenge(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor().await?;
    let path = link_path(&user).await?;

    app.get(&path)
        .await
        .assert_redirect_to("/two-factor-challenge")
        .assert_session_has("login.id", user.id)
        .assert_session_has("login.remember", false)
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_link_makes_a_new_session_id_before_the_challenge(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor().await?;
    let before = app.get("/login").await;
    let path = link_path(&user).await?;

    let after = app.get(&path).with_cookies_from(&before).await;
    after.assert_redirect_to("/two-factor-challenge");

    assert!(after.cookie(&session_cookie()).is_some());
    assert_ne!(before.cookie(&session_cookie()), after.cookie(&session_cookie()));

    Ok(())
}

#[laravel::test]
async fn a_signed_in_user_stays_signed_in_after_the_link_of_another_user(app: Application) -> laravel::Result<()> {
    let signed_in = create!(User::factory() { email: "signed-in@example.com" }).await?;
    let other = user_with_two_factor().await?;
    let path = link_path(&other).await?;

    // A real login, so the session holds the user. `acting_as` does not write the session.
    let login = app
        .post("/login")
        .form([("email", "signed-in@example.com"), ("password", "password")])
        .await;
    login.assert_authenticated_as(&signed_in);

    let response = app.get(&path).with_cookies_from(&login).await;
    response
        .assert_redirect_to("/two-factor-challenge")
        .assert_authenticated_as(&signed_in);

    // The challenge page is for guests only, so it sends the user away.
    app.get("/two-factor-challenge")
        .with_cookies_from(&response)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&signed_in);

    Ok(())
}

#[laravel::test]
async fn the_right_code_logs_in_after_the_link(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor().await?;
    let path = link_path(&user).await?;

    let link = app.get(&path).await;
    link.assert_redirect_to("/two-factor-challenge");

    let code = two_factor::code_at(SECRET, two_factor::current_step()).unwrap();
    app.post("/two-factor-challenge")
        .with_cookies_from(&link)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    // The link does not work again.
    app.get(&path)
        .await
        .assert_redirect_to("/login")
        .assert_invalid(&["email"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_wrong_code_after_the_link_does_not_log_in(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor().await?;
    let path = link_path(&user).await?;

    let link = app.get(&path).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&link)
        .from("/two-factor-challenge")
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_link_logs_in_a_user_with_unconfirmed_two_factor(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { two_factor_secret: two_factor::encrypt(SECRET)? }).await?;
    let path = link_path(&user).await?;

    app.get(&path)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn a_changed_link_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let path = link_path(&user).await?;
    let (route, query) = path.split_once('?').unwrap();
    let nonce = route.rsplit('/').next().unwrap();
    let signature = query.split("signature=").nth(1).unwrap();

    let changed = [
        path.replacen(&format!("/link/{}/", user.id), &format!("/link/{}/", other.id), 1),
        path.replacen(nonce, &"x".repeat(40), 1),
        route.to_owned(),
        format!("{route}?signature={signature}"),
        path.replacen("expires=", "expires=9", 1),
        format!("{path}&signature={signature}"),
        format!("{path}&extra=1"),
        path.replacen(signature, &"0".repeat(64), 1),
    ];

    for path in changed {
        app.get(&path)
            .await
            .assert_redirect_to("/login")
            .assert_invalid(&["email"])
            .assert_guest();
    }

    // The bad visits did not use up the nonce.
    app.get(&path).await.assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn the_link_expires_after_15_minutes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let path = link_path(&user).await?;

    app.travel(16.minutes());

    app.get(&path).await.assert_redirect_to("/login").assert_guest();

    Ok(())
}

#[laravel::test]
async fn parallel_visits_log_in_one_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let path = link_path(&user).await?;
    let (route, _) = path.split_once('?').unwrap();
    let nonce = route.rsplit('/').next().unwrap().to_owned();

    let results = futures_join(user.id, &nonce).await?;

    assert_eq!(results.iter().filter(|user| user.is_some()).count(), 1);
    let _ = app;

    Ok(())
}

async fn futures_join(user_id: i64, nonce: &str) -> laravel::Result<Vec<Option<User>>> {
    let (a, b, c, d) = tokio::join!(
        login_link::consume(user_id, nonce),
        login_link::consume(user_id, nonce),
        login_link::consume(user_id, nonce),
        login_link::consume(user_id, nonce),
    );

    Ok(vec![a?, b?, c?, d?])
}

#[laravel::test]
async fn the_link_is_throttled(app: Application) -> laravel::Result<()> {
    for _ in 0..10 {
        app.get("/login/link/1/nonce").await.assert_redirect_to("/login");
    }

    app.get("/login/link/1/nonce").await.assert_status(429);

    Ok(())
}

#[laravel::test]
async fn a_text_user_id_answers_404(app: Application) -> laravel::Result<()> {
    app.get("/login/link/abc/nonce").await.assert_status(404);

    Ok(())
}
