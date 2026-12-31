//! The port of `tests/Feature/Auth/PasswordResetTest.php`, with the throttle and the token rules
//! of INVENTORY 5.4.

mod support;

use app::models::User;
use app::services::api_tokens;
use laravel::auth::ResetPasswordEmail;
use laravel::hash;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::taylor;

/// A server that sends email. The default test app writes it to the log.
fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

/// Asks for a link and returns the token of the queued mail.
async fn reset_token(app: &Application, mail: &mail::MailFake, email: &str) -> String {
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", email)])
        .await
        .assert_redirect_to("/forgot-password");

    let queued = mail.queued::<ResetPasswordEmail>();
    queued.last().expect("a reset mail").mailable().token.clone()
}

#[laravel::test(app = mail_app)]
async fn the_forgot_password_page_renders(app: Application) -> laravel::Result<()> {
    taylor().await?;

    app.get("/forgot-password")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ForgotPassword")
        .equals("status", json!(null))
        .equals("command", json!(null));

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_reset_link_can_be_requested(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;
    let mail = mail::fake();

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "Taylor@Example.com")])
        .await
        .assert_redirect_to("/forgot-password")
        .assert_session_has("status", "We have emailed your password reset link.");

    mail.assert_queued_where::<ResetPasswordEmail>(|email| email.has_to(&user.email));

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn an_unknown_email_gets_the_same_answer_and_no_mail(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "nobody@example.com")])
        .await
        .assert_session_has("status", "We have emailed your password reset link.");

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_second_request_within_a_minute_gets_the_wait_error(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();

    for email in ["taylor@example.com", "nobody@example.com"] {
        app.post("/forgot-password").form([("email", email)]).await;
        app.post("/forgot-password")
            .from("/forgot-password")
            .form([("email", email)])
            .await
            .assert_invalid_messages(&[("email", "Please wait before retrying.")]);
    }

    mail.assert_queued_times::<ResetPasswordEmail>(1);

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn the_reset_page_renders(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();
    let token = reset_token(&app, &mail, "taylor@example.com").await;

    app.get(format!("/reset-password/{token}?email=taylor%40example.com"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("email", "taylor@example.com")
        .equals("token", token.as_str())
        .has("passwordRules")
        .equals("passwordHint", json!(null));

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn the_password_can_be_reset_with_a_valid_token(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;
    let other = create!(User::factory() { email: "other@example.com" }).await?;
    let token_of_user = api_tokens::create_token(&user, "agent", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    let token_of_other = api_tokens::create_token(&other, "agent", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    let mail = mail::fake();
    let token = reset_token(&app, &mail, "taylor@example.com").await;

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", "new-password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/login")
        .assert_session_has("status", "Your password has been reset.");

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);

    // The reset revokes each API token of the user, and no token of another user.
    assert!(api_tokens::authenticate(&token_of_user).await?.is_none());
    assert!(api_tokens::authenticate(&token_of_other).await?.is_some());

    // The link works one time.
    app.post("/reset-password")
        .from("/reset-password/x")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", "other-password"),
        ])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn the_password_cannot_be_reset_with_an_invalid_token(app: Application) -> laravel::Result<()> {
    taylor().await?;

    app.post("/reset-password")
        .from("/reset-password/invalid-token")
        .form([
            ("token", "invalid-token"),
            ("email", "taylor@example.com"),
            ("password", "newpassword123"),
        ])
        .await
        .assert_invalid_messages(&[("email", "This password reset token is invalid.")]);

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_failed_reset_does_not_flash_the_token_or_the_passwords(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();
    let token = reset_token(&app, &mail, "taylor@example.com").await;

    app.post("/reset-password")
        .from("/reset-password/x")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            // bcrypt reads 72 bytes, so a longer password is an error.
            ("password", "x".repeat(73).as_str()),
        ])
        .await
        .assert_invalid(&["password"])
        .assert_session_has_input("email", "taylor@example.com")
        .assert_session_missing_input("token")
        .assert_session_missing_input("password");

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_reset_token_expires_after_60_minutes(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();
    let token = reset_token(&app, &mail, "taylor@example.com").await;

    app.travel(61.minutes());

    app.post("/reset-password")
        .from("/reset-password/x")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", "new-password"),
        ])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_logged_in_user_cannot_open_the_reset_pages(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;

    app.get("/forgot-password")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn the_reset_link_uses_app_url_and_not_the_host_of_the_request(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();

    // 127.0.0.1 is a trusted host, but the link still uses APP_URL.
    app.post("http://127.0.0.1:9999/forgot-password")
        .header("x-forwarded-proto", "https")
        .form([("email", "taylor@example.com")])
        .await
        .assert_redirect();

    let queued = mail.queued::<ResetPasswordEmail>();
    let url = &queued.last().expect("a reset mail").mailable().url;
    assert!(url.starts_with("http://localhost/reset-password/"), "{url}");
    assert!(url.ends_with("?email=taylor%40example.com"), "{url}");

    Ok(())
}

/// The server sends no email. The page gives the command, and it says the same for each email.
#[laravel::test]
async fn a_server_with_no_mail_shows_the_command_and_sends_nothing(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();

    for email in ["taylor@example.com", "nobody@example.com", "taylor@example.com"] {
        let response = app
            .post("/forgot-password")
            .from("/forgot-password")
            .form([("email", email)])
            .await;
        response
            .assert_redirect_to("/forgot-password")
            .assert_valid(&["email"])
            .assert_session_missing("status");

        app.get("/forgot-password")
            .with_cookies_from(&response)
            .await
            .assert_inertia()
            .equals("status", json!(null))
            .equals("command", "docker exec mothtrap mothtrap user:password you@example.com");
    }

    mail.assert_nothing_sent();

    Ok(())
}

/// The operator can give the container another name, and the command uses it.
#[laravel::test(app = named_container_app)]
async fn the_command_has_the_name_of_the_container(app: Application) -> laravel::Result<()> {
    app.get("/forgot-password")
        .await
        .assert_inertia()
        .equals("command", "docker exec errors mothtrap user:password you@example.com");

    Ok(())
}

fn named_container_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_CONTAINER", "errors")
        .create()
}

/// A person changes the password when somebody else can read their email. A reset link from before
/// the change must not set another password.
#[laravel::test(app = mail_app)]
async fn a_password_change_ends_the_open_reset_link(app: Application) -> laravel::Result<()> {
    let user = taylor().await?;
    let mail = mail::fake();
    let token = reset_token(&app, &mail, "taylor@example.com").await;

    app.put("/settings/password")
        .acting_as(&user)
        .form([
            ("current_password", "secret-password"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_valid(&[]);
    app.post("/logout").await;

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", "other-password"),
        ])
        .await
        .assert_invalid(&["email"]);

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);

    Ok(())
}

/// Wrong passwords from many addresses lock the login of an email. A reset link proves who the person
/// is, so the new password works at once.
#[laravel::test(app = mail_app)]
async fn a_reset_ends_the_login_lock_of_the_email(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();
    let login = async |address: [u8; 4], password: &str| {
        app.post("/login")
            .with_ip(std::net::IpAddr::from(address))
            .from("/login")
            .form([("email", "taylor@example.com"), ("password", password)])
            .await
    };
    for address in 1..=5u8 {
        for _ in 0..4 {
            login([203, 0, 113, address], "wrong").await;
        }
    }
    login([198, 51, 100, 9], "secret-password")
        .await
        .assert_invalid_messages(&[("email", "Too many login attempts. Please try again in")]);

    let token = reset_token(&app, &mail, "taylor@example.com").await;
    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "Taylor@Example.com"),
            ("password", "new-password"),
        ])
        .await
        .assert_redirect_to("/login");

    login([198, 51, 100, 9], "new-password").await.assert_valid(&[]);

    Ok(())
}
