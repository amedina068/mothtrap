mod support;

use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::taylor;

#[laravel::test]
async fn the_login_page_renders(app: Application) -> laravel::Result<()> {
    taylor().await?;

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
    let user = taylor().await?;

    app.post("/login")
        .form([("email", "Taylor@Example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn a_login_returns_to_the_intended_page(app: Application) -> laravel::Result<()> {
    taylor().await?;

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
    taylor().await?;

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
    taylor().await?;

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
    let user = taylor().await?;

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_logged_in_user_skips_the_login_page(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;

    app.get("/login")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");
    app.get("/").acting_as(&user).await.assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn log_out_clears_the_browser_history(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;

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
    taylor().await?;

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

/// The cache store of the image.
fn database_cache_app() -> Application {
    app::testing::configure()
        .with_envs([("CACHE_STORE", "database")])
        .create()
}

#[laravel::test]
async fn parallel_wrong_passwords_do_not_pass_the_limit_of_the_email(app: Application) -> laravel::Result<()> {
    try_forty_wrong_passwords_at_one_time(app).await
}

#[laravel::test(app = database_cache_app)]
async fn parallel_wrong_passwords_do_not_pass_the_limit_in_the_database(app: Application) -> laravel::Result<()> {
    try_forty_wrong_passwords_at_one_time(app).await
}

/// Sends one wrong password from each address at one time. Returns how many of them the server checked.
async fn checked_wrong_passwords(app: &Application, addresses: impl Iterator<Item = [u8; 4]>) -> usize {
    let answers = futures_util::future::join_all(addresses.map(|address| {
        app.post("/login")
            .with_ip(std::net::IpAddr::from(address))
            .json(serde_json::json!({ "email": "taylor@example.com", "password": "wrong" }))
            .into_future()
    }))
    .await;

    let mut checked = 0;
    for answer in answers {
        answer.assert_unprocessable();
        let error = answer.json()["errors"]["email"][0]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if error == "These credentials do not match our records." {
            checked += 1;
        } else {
            assert!(
                error.starts_with("Too many login attempts. Please try again in "),
                "{error}"
            );
        }
    }

    checked
}

/// Many requests at one time must not pass the limit for one email together.
async fn try_forty_wrong_passwords_at_one_time(app: Application) -> laravel::Result<()> {
    taylor().await?;

    // Forty addresses, so no address is over its own limit.
    let checked = checked_wrong_passwords(&app, (1..=40).map(|address| [203, 0, 113, address])).await;
    assert_eq!(checked, 20);

    // The refused requests do not make the lock longer: it ends in less than one hour.
    app.travel(59.minutes());
    app.post("/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn one_address_uses_five_tries_of_the_email(app: Application) -> laravel::Result<()> {
    try_forty_wrong_passwords_from_one_address(app).await
}

#[laravel::test(app = database_cache_app)]
async fn one_address_uses_five_tries_of_the_email_in_the_database(app: Application) -> laravel::Result<()> {
    try_forty_wrong_passwords_from_one_address(app).await
}

/// The logins that the limit of the address refuses do not use the tries of the email.
async fn try_forty_wrong_passwords_from_one_address(app: Application) -> laravel::Result<()> {
    taylor().await?;
    app.freeze_time();
    let one_address = || std::iter::repeat_n([203, 0, 113, 1], 40);

    assert_eq!(checked_wrong_passwords(&app, one_address()).await, 5);

    // After the minute, the correct password works from the same address, and it clears both counts.
    app.travel(61.seconds());
    app.post("/login")
        .with_ip(std::net::IpAddr::from([203, 0, 113, 1]))
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard");

    assert_eq!(checked_wrong_passwords(&app, one_address()).await, 5);
    let others = (1..=40).map(|address| [198, 51, 100, address]);
    assert_eq!(checked_wrong_passwords(&app, others).await, 15);

    Ok(())
}

/// A JSON client gets the lockout as each other refused login: 422 with the message on the email.
#[laravel::test]
async fn the_lockout_of_a_json_client_is_422(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let login = |password: &'static str| {
        app.post("/login")
            .json(serde_json::json!({ "email": "taylor@example.com", "password": password }))
    };

    for _ in 0..5 {
        login("wrong").await.assert_unprocessable();
    }

    let locked = login("secret-password").await;
    locked.assert_unprocessable();
    let error = locked.json()["errors"]["email"][0]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        error.starts_with("Too many login attempts. Please try again in ") && error.ends_with('.'),
        "{error}"
    );

    // The lockout ends after one minute, and the right password then works.
    app.travel(61.seconds());
    app.post("/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

/// One host can use each address of its IPv6 /64 network.
#[laravel::test]
async fn the_addresses_of_one_ipv6_network_share_the_login_limit(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let login = |address: String, password: &'static str| {
        app.post("/login")
            .with_ip(address.parse::<std::net::IpAddr>().expect("an address"))
            .from("/login")
            .form([("email", "taylor@example.com"), ("password", password)])
    };

    for host in 1..=5 {
        login(format!("2001:db8:1:2::{host}"), "wrong").await;
    }

    login("2001:db8:1:2::99".to_owned(), "secret-password")
        .await
        .assert_invalid_messages(&[("email", "Too many login attempts. Please try again in")])
        .assert_guest();
    login("2001:db8:1:3::1".to_owned(), "secret-password")
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}
