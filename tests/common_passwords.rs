//! The production rule that refuses a common password, on each form that sets one.

mod support;

use app::models::{Organization, OrganizationInvitation, Role, User};
use app::services::{instance_setup, password_rules};
use laravel::auth::ResetPasswordEmail;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::taylor;

const TOO_COMMON: &[(&str, &str)] = &[("password", "This password is too common. Choose another one.")];

/// The rule of production. The test database refuses `APP_ENV=production`.
fn production_app() -> Application {
    app::testing::configure_with_mail()
        .with_services(|app| {
            app.instance(password_rules::rule(true));
        })
        .create()
}

#[laravel::test(app = production_app)]
async fn setup_refuses_a_common_password_and_the_email(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;
    let form = |password| {
        [
            ("token", token.as_str()),
            ("name", "Ada Example"),
            ("email", "ada@example.com"),
            ("password", password),
        ]
    };

    for password in [
        "PasswordPassword",
        "123456789012",
        "aaaaaaaaaaaaa",
        "zyxwvutsrqpon",
        "ADA@example.com",
    ] {
        app.post("/setup")
            .form(form(password))
            .await
            .assert_invalid_messages(TOO_COMMON);
    }
    assert!(!User::query().exists().await?);

    // The form says one thing about a short password: its length.
    app.post("/setup")
        .form(form("aaaaaaaaaaa"))
        .await
        .assert_invalid_messages(&[("password", "The password field must be at least 12 characters.")]);

    app.post("/setup")
        .form(form("ada likes green tea"))
        .await
        .assert_valid(&[])
        .assert_redirect();

    Ok(())
}

#[laravel::test(app = production_app)]
async fn an_invitation_refuses_a_common_password_and_the_email(app: Application) -> laravel::Result<()> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
    })
    .await?;
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email: "dev@example.com",
        role: Role::Member,
        token_hash: OrganizationInvitation::hash_token("the-token"),
        expires_at: laravel::now().plus(7.days()),
    })
    .await?;

    for password in ["password1234", "Dev@Example.com"] {
        app.post("/invitations/the-token")
            .form([("name", "Dev Example"), ("password", password)])
            .await
            .assert_invalid_messages(TOO_COMMON)
            .assert_guest();
    }

    Ok(())
}

#[laravel::test(app = production_app)]
async fn a_refused_reset_keeps_the_link(app: Application) -> laravel::Result<()> {
    taylor().await?;
    let mail = mail::fake();
    app.post("/forgot-password")
        .form([("email", "taylor@example.com")])
        .await;
    let token = mail
        .queued::<ResetPasswordEmail>()
        .last()
        .expect("a reset mail")
        .mailable()
        .token
        .clone();
    let form = |password| {
        [
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", password),
        ]
    };

    for password in ["qwerty123456", "Taylor@Example.com"] {
        app.post("/reset-password")
            .form(form(password))
            .await
            .assert_invalid_messages(TOO_COMMON);
    }

    app.post("/reset-password")
        .form(form("taylor likes green tea"))
        .await
        .assert_valid(&[])
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = production_app)]
async fn the_security_page_refuses_a_common_password_and_the_email(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "grace@example.com" }).await?;

    for password in ["administrator", "Grace@Example.com"] {
        app.put("/settings/password")
            .acting_as(&user)
            .from("/settings/security")
            .form([
                ("current_password", "password"),
                ("password", password),
                ("password_confirmation", password),
            ])
            .await
            .assert_invalid_messages(TOO_COMMON);
    }

    Ok(())
}

/// A local instance accepts each password, as before.
#[laravel::test]
async fn other_environments_accept_a_common_password(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put("/settings/password")
        .acting_as(&user)
        .from("/settings/security")
        .form([
            ("current_password", "password"),
            ("password", "123456789012"),
            ("password_confirmation", "123456789012"),
        ])
        .await
        .assert_valid(&[]);

    Ok(())
}
