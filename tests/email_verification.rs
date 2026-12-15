//! The ports of `tests/Feature/Auth/EmailVerificationTest.php` and
//! `tests/Feature/Auth/VerificationNotificationTest.php`.

use app::models::User;
use laravel::auth::{MustVerifyEmail, VerificationEmail};
use laravel::mail;
use laravel::testing::prelude::*;

/// Sends a verification mail to the user and returns the path and the query of its link.
async fn verification_link(app: &Application, mail: &mail::MailFake, user: &User) -> String {
    app.post("/email/verification-notification").acting_as(user).await;

    let queued = mail.queued::<VerificationEmail>();
    let url = queued.last().expect("a verification mail").mailable().url.clone();

    url.strip_prefix("http://localhost").unwrap_or(&url).to_owned()
}

#[laravel::test]
async fn the_verification_notice_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.get("/email/verify")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/VerifyEmail");

    Ok(())
}

#[laravel::test]
async fn unverified_users_go_to_the_verification_notice(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    for path in ["/settings/appearance", "/projects", "/dashboard"] {
        app.get(path).acting_as(&user).await.assert_redirect_to("/email/verify");
    }

    Ok(())
}

#[laravel::test]
async fn the_email_can_be_verified(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let mail = mail::fake();
    let link = verification_link(&app, &mail, &user).await;

    app.get(&link)
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard?verified=1");

    assert!(User::find_or_fail(user.id).await?.has_verified_email());

    Ok(())
}

#[laravel::test]
async fn the_email_is_not_verified_with_an_invalid_hash(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let mail = mail::fake();
    let link = verification_link(&app, &mail, &user).await;
    let changed = link.replacen(&format!("/{}/", user.id), &format!("/{}/0000", user.id), 1);

    app.get(&changed).acting_as(&user).await.assert_status(403);

    assert!(!User::find_or_fail(user.id).await?.has_verified_email());

    Ok(())
}

#[laravel::test]
async fn the_email_is_not_verified_with_the_link_of_another_user(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let other = User::factory().unverified().create().await?;
    let mail = mail::fake();
    let link = verification_link(&app, &mail, &other).await;

    app.get(&link).acting_as(&user).await.assert_status(403);

    assert!(!User::find_or_fail(user.id).await?.has_verified_email());
    assert!(!User::find_or_fail(other.id).await?.has_verified_email());

    Ok(())
}

#[laravel::test]
async fn a_verified_user_goes_from_the_notice_to_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/email/verify")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn an_already_verified_user_opens_the_link_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let mail = mail::fake();
    let link = verification_link(&app, &mail, &user).await;
    app.get(&link).acting_as(&user).await;

    let user = User::find_or_fail(user.id).await?;
    app.get(&link)
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard?verified=1");

    Ok(())
}

#[laravel::test]
async fn the_notification_is_sent(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let mail = mail::fake();

    app.post("/email/verification-notification")
        .acting_as(&user)
        .from("/email/verify")
        .await
        .assert_redirect_to("/email/verify")
        .assert_session_has("status", "verification-link-sent");

    mail.assert_queued_where::<VerificationEmail>(|email| email.has_to(&user.email));

    Ok(())
}

#[laravel::test]
async fn no_notification_is_sent_to_a_verified_user(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mail = mail::fake();

    app.post("/email/verification-notification")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn the_resend_is_throttled(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;
    let _mail = mail::fake();

    for _ in 0..6 {
        app.post("/email/verification-notification")
            .acting_as(&user)
            .await
            .assert_redirect();
    }

    app.post("/email/verification-notification")
        .acting_as(&user)
        .await
        .assert_status(429);

    Ok(())
}
