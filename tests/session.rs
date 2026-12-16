use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

async fn user() -> laravel::Result<User> {
    create!(User::factory() {
        email: "taylor@example.com",
        password: "secret-password",
    })
    .await
}

#[laravel::test]
async fn the_login_page_renders(app: Application) -> laravel::Result<()> {
    user().await?;

    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Login")
        .equals("canResetPassword", true)
        .equals("auth.user", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_user_logs_in_and_goes_to_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = user().await?;

    app.post("/login")
        .form([("email", "Taylor@Example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn a_login_returns_to_the_intended_page(app: Application) -> laravel::Result<()> {
    user().await?;

    let guest = app.get("/projects").await;
    guest.assert_redirect_to("/login");

    app.post("/login")
        .with_cookies_from(&guest)
        .form([
            ("email", "taylor@example.com"),
            ("password", "secret-password"),
            ("remember", "on"),
        ])
        .await
        .assert_redirect_to("/projects");

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_shows_an_error_on_the_email(app: Application) -> laravel::Result<()> {
    user().await?;

    app.post("/login")
        .from("/login")
        .form([("email", "taylor@example.com"), ("password", "wrong")])
        .await
        .assert_invalid_messages(&[("email", "These credentials do not match our records.")])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_sixth_wrong_password_shows_the_lockout_message(app: Application) -> laravel::Result<()> {
    user().await?;

    for _ in 0..5 {
        app.post("/login")
            .form([("email", "taylor@example.com"), ("password", "wrong")])
            .await;
    }

    app.post("/login")
        .from("/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_invalid_messages(&[("email", "Too many login attempts. Please try again in")])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_user_with_two_factor_goes_to_the_challenge(app: Application) -> laravel::Result<()> {
    create!(User::factory() {
        email: "taylor@example.com",
        password: "secret-password",
        two_factor_secret: "secret",
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;

    app.post("/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/two-factor-challenge")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_user_logs_out(app: Application) -> laravel::Result<()> {
    let user = user().await?;

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_logged_in_user_skips_the_login_page(app: Application) -> laravel::Result<()> {
    let user = user().await?;

    app.get("/login")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");
    app.get("/").acting_as(&user).await.assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn log_out_clears_the_browser_history(app: Application) -> laravel::Result<()> {
    let user = user().await?;

    app.post("/logout")
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_see_html(r#""clearHistory":true"#);

    Ok(())
}

#[laravel::test]
async fn twenty_wrong_passwords_from_many_addresses_lock_the_email(app: Application) -> laravel::Result<()> {
    user().await?;

    // Four wrong passwords from each of five addresses: no address is over its own limit.
    for address in 1..=5u8 {
        let ip = std::net::IpAddr::from([203, 0, 113, address]);
        for _ in 0..4 {
            app.post("/login")
                .with_ip(ip)
                .from("/login")
                .form([("email", "taylor@example.com"), ("password", "wrong")])
                .await
                .assert_invalid_messages(&[("email", "These credentials do not match our records.")]);
        }
    }

    // The email is locked for each address, also with the right password.
    app.post("/login")
        .with_ip(std::net::IpAddr::from([198, 51, 100, 9]))
        .from("/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_invalid_messages(&[("email", "Too many login attempts. Please try again in")])
        .assert_guest();

    // After one hour the right password works again.
    app.travel(61.minutes());
    app.post("/login")
        .with_ip(std::net::IpAddr::from([198, 51, 100, 9]))
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}
