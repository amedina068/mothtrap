//! With single sign-on, only the instance owner can use a password. No answer tells who the owner
//! is, or who has an account.

use app::models::{Role, User};
use app::services::users;
use laravel::hash::{self, Password};
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::provider::{Provider, member, on, organization};

const OWNER: &str = "owner@example.com";
const MEMBER: &str = "member@example.com";
const NOBODY: &str = "nobody@example.com";
const OWNER_ONLY: &str = "This email and password do not work. Only the instance owner can use a password.";

/// The instance owner, and an organization owner who is not the instance owner.
async fn people() -> laravel::Result<(User, User)> {
    let organization = organization().await?;
    let owner = member(&organization, OWNER, Role::Owner).await?;
    User::query()
        .filter(User::id.eq(owner.id))
        .update()
        .is_owner(true)
        .await?;

    let owner = User::find_or_fail(owner.id).await?;

    Ok((owner, member(&organization, MEMBER, Role::Owner).await?))
}

fn error<'a>(response: &'a TestResponse, field: &str) -> Option<&'a str> {
    response
        .session("errors")?
        .pointer(&format!("/default/{field}/0"))?
        .as_str()
}

#[laravel::test(app = on)]
async fn the_login_page_has_the_button(app: Application) -> laravel::Result<()> {
    people().await?;

    app.get("/login")
        .await
        .assert_inertia()
        .equals("ssoUrl", "http://localhost/auth/oidc/redirect");

    Ok(())
}

#[laravel::test(app = on)]
async fn only_the_instance_owner_logs_in_with_a_password(app: Application) -> laravel::Result<()> {
    let (owner, _) = people().await?;

    for (email, password) in [
        (MEMBER, "secret-password"),
        (MEMBER, "wrong"),
        (OWNER, "wrong"),
        (NOBODY, "secret-password"),
    ] {
        let refused = app
            .post("/login")
            .from("/login")
            .form([("email", email), ("password", password)])
            .await;
        refused.assert_guest().assert_redirect_to("/login");
        refused.assert_invalid(&["email"]);
        assert_eq!(error(&refused, "email"), Some(OWNER_ONLY), "{email}");
    }

    app.post("/login")
        .form([("email", OWNER), ("password", "secret-password")])
        .await
        .assert_authenticated_as(&owner);

    Ok(())
}

/// The lock of the form comes at the same try with and without a correct password between the wrong
/// ones. A count that the correct password clears tells which guess was correct.
#[laravel::test(app = on)]
async fn the_correct_password_of_a_member_counts_as_a_wrong_one(app: Application) -> laravel::Result<()> {
    people().await?;

    for guesses in [
        ["wrong-password"; 7],
        ["secret-password"; 7],
        [
            "wrong-password",
            "wrong-password",
            "wrong-password",
            "secret-password",
            "wrong-password",
            "wrong-password",
            "secret-password",
        ],
    ] {
        for email in [MEMBER, NOBODY] {
            for (index, password) in guesses.into_iter().enumerate() {
                let answer = app
                    .post("/login")
                    .form([("email", email), ("password", password)])
                    .await;
                answer.assert_guest();
                let locked = error(&answer, "email").unwrap().contains("Too many login attempts");
                assert_eq!(locked, index >= 5, "{email}: try {index} with {password}");
            }
        }
        // The address and the email can start again.
        app.travel(2.hours());
    }

    Ok(())
}

/// The framework counts `josé@example.com` and `jose@example.com` as one email. The counts of the app
/// must do the same, or the lock of the framework tells if the first password was correct.
#[laravel::test(app = on)]
async fn an_accent_in_the_email_does_not_tell_which_password_was_correct(app: Application) -> laravel::Result<()> {
    member(&organization().await?, "jose@example.com", Role::Member).await?;
    let mut answers = Vec::new();

    for first in ["secret-password", "wrong-password"] {
        let mut errors = Vec::new();
        for (email, password) in
            std::iter::once(("jose@example.com", first)).chain([("José@example.com", "any-password"); 5])
        {
            let answer = app
                .post("/login")
                .form([("email", email), ("password", password)])
                .await;
            answer.assert_guest();
            errors.push(error(&answer, "email").unwrap().contains("Too many login attempts"));
        }
        answers.push(errors);
        app.travel(2.hours());
    }

    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0], [false, false, false, false, false, true]);

    Ok(())
}

/// The tries of one address do not stop the owner at another address, and never stop the login with
/// the identity provider.
#[laravel::test(app = on)]
async fn one_address_cannot_lock_the_login_of_another_person(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (owner, member) = people().await?;

    for email in [OWNER, MEMBER] {
        for _ in 0..40 {
            app.post("/login")
                .with_ip(std::net::IpAddr::from([203, 0, 113, 1]))
                .form([("email", email), ("password", "wrong-password")])
                .await
                .assert_guest();
        }
    }

    app.post("/login")
        .with_ip(std::net::IpAddr::from([198, 51, 100, 9]))
        .form([("email", OWNER), ("password", "secret-password")])
        .await
        .assert_authenticated_as(&owner);
    provider
        .log_in(&app, &json!({ "email": MEMBER }))
        .await
        .assert_authenticated_as(&member);

    Ok(())
}

#[laravel::test(app = on)]
async fn only_the_instance_owner_gets_a_reset_link(app: Application) -> laravel::Result<()> {
    people().await?;
    let mail = mail::fake();

    for email in [MEMBER, NOBODY, OWNER] {
        let answer = app
            .post("/forgot-password")
            .from("/forgot-password")
            .form([("email", email)])
            .await;
        answer.assert_redirect_to("/forgot-password");
        assert_eq!(
            answer.session("status"),
            Some(&json!(
                "Only an instance owner gets a reset link by email. Each other user logs in with single sign-on."
            ))
        );
    }

    let sent = mail.queued::<laravel::auth::ResetPasswordEmail>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].mailable().url.contains("owner%40example.com"));

    Ok(())
}

/// A link that was made before single sign-on came on.
#[laravel::test(app = on)]
async fn a_reset_link_works_only_for_the_instance_owner(app: Application) -> laravel::Result<()> {
    let (owner, person) = people().await?;
    let reset = async |user: &User, token: String| {
        app.post("/reset-password")
            .form([
                ("token", token.as_str()),
                ("email", user.email.as_str()),
                ("password", "a-new-long-password"),
            ])
            .await
    };
    let token = async |user: &User| -> laravel::Result<String> {
        let link = users::reset_link(user).await?;
        Ok(link.split(['/', '?']).nth(4).unwrap().to_owned())
    };

    let wrong_token = reset(&person, "wrong".to_owned()).await;
    let refused = reset(&person, token(&person).await?).await;
    assert_eq!(error(&refused, "email"), error(&wrong_token, "email"));
    assert!(error(&refused, "email").is_some());
    let found = User::find_or_fail(person.id).await?;
    assert_eq!(found.password, person.password);

    reset(&owner, token(&owner).await?).await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = on)]
async fn only_the_instance_owner_changes_a_password(app: Application) -> laravel::Result<()> {
    let (owner, person) = people().await?;
    let form = [
        ("current_password", "secret-password"),
        ("password", "a-new-long-password"),
        ("password_confirmation", "a-new-long-password"),
    ];

    app.put("/settings/password")
        .acting_as(&person)
        .form(form)
        .await
        .assert_invalid(&["current_password"]);
    app.put("/settings/password")
        .acting_as(&owner)
        .form(form)
        .await
        .assert_valid(&["current_password", "password"]);

    let changed = User::find_or_fail(owner.id).await?;
    assert!(hash::check(&Password::from("a-new-long-password"), &changed.password).await);
    let same = User::find_or_fail(person.id).await?;
    assert_eq!(same.password, person.password);

    Ok(())
}

#[laravel::test(app = on)]
async fn the_security_page_tells_the_truth(app: Application) -> laravel::Result<()> {
    let (owner, person) = people().await?;

    for (user, has_password) in [(owner, true), (person, false)] {
        app.get("/settings/security")
            .acting_as(&user)
            .with_session(json!({ "auth.password_confirmed_at": laravel::now().timestamp().as_second() }))
            .await
            .assert_inertia()
            .equals("canUsePassword", has_password);
    }

    Ok(())
}

/// The reset link of the CLI has the same rule, so it does not give a link that cannot work.
#[laravel::test(app = on)]
async fn the_cli_makes_a_reset_link_only_for_the_instance_owner(app: Application) -> laravel::Result<()> {
    people().await?;

    let refused = app.command_args(["user:password", MEMBER, "--json"]).await;
    refused.assert_failed();
    assert!(refused.output().contains("single_sign_on"), "{}", refused.output());
    assert!(!refused.output().contains("/reset-password/"));

    let made = app.command_args(["user:password", OWNER, "--json"]).await;
    assert!(made.output().contains("/reset-password/"), "{}", made.output());

    Ok(())
}

/// An open session continues to work.
#[laravel::test(app = on)]
async fn an_open_session_stays(app: Application) -> laravel::Result<()> {
    let (_, person) = people().await?;

    app.get("/projects").acting_as(&person).await.assert_ok();

    Ok(())
}

#[laravel::test(app = on)]
async fn a_guest_with_an_invitation_gets_the_button_and_no_form(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    member(&organization, MEMBER, Role::Member).await?;
    crate::provider::invite(&organization, "for-ada", crate::provider::EMAIL, Role::Admin).await?;
    crate::provider::invite(&organization, "for-member", MEMBER, Role::Admin).await?;

    // The page is the same for an email with an account and for a new email.
    for token in ["for-ada", "for-member"] {
        app.get(format!("/invitations/{token}"))
            .await
            .assert_inertia()
            .equals("mode", "sso");
    }

    // A form with a password makes no account.
    let start = app
        .post("/invitations/for-ada")
        .form([("name", "Eve"), ("password", "a-long-password")])
        .await;
    assert_eq!(User::query().count().await?, 1);

    let (joined, _) = provider.come_back(&app, &start, &json!({})).await;
    joined.assert_redirect_to("/projects");
    assert_eq!(joined.session("url.intended"), None);
    assert_eq!(User::query().count().await?, 2);

    // A person with an account comes back to the invitation, and joins with one click.
    let start = app.post("/invitations/for-member").await;
    let (back, _) = provider
        .come_back(&app, &start, &json!({ "sub": "member-1", "email": MEMBER }))
        .await;
    back.assert_redirect_to("/invitations/for-member");
    app.get("/invitations/for-member")
        .with_cookies_from(&back)
        .await
        .assert_inertia()
        .equals("mode", "join");

    Ok(())
}

/// The person logs in with another email than the email of the invitation.
#[laravel::test(app = on)]
async fn an_invitation_is_only_for_its_email(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    crate::provider::invite(&organization, "token", "other@example.com", Role::Owner).await?;

    let start = app.post("/invitations/token").await;
    let (refused, _) = provider.come_back(&app, &start, &json!({})).await;

    crate::provider::failure(&app, &refused).await;
    assert_eq!(User::query().count().await?, 0);

    Ok(())
}
