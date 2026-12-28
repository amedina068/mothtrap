//! The confirmation of a logged-in user with the identity provider.

use app::models::{Role, User, UserIdentity};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::provider::{EMAIL, ISSUER, Provider, authorize_query, find, identity, member, on, organization, with};

const CONFIRM_PAGE: &str = "/user/confirm-password?return=%2Fsettings%2Fsecurity";
const CONFIRMED_AT: &str = "auth.password_confirmed_at";

fn google() -> Application {
    with(&[("OIDC_ISSUER", GOOGLE)])
}

const GOOGLE: &str = "https://accounts.google.com";

fn microsoft() -> Application {
    with(&[(
        "OIDC_ISSUER",
        "https://login.microsoftonline.com/11111111-2222-3333-4444-555555555555/v2.0",
    )])
}

/// Ada after a login with the provider, and the first answer of the security page.
async fn ada(app: &Application, provider: &Provider) -> laravel::Result<(User, TestResponse)> {
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    let session = provider.log_in(app, &json!({})).await;
    session.assert_authenticated_as(&user);
    let guarded = app.get("/settings/security").with_cookies_from(&session).await;
    guarded.assert_redirect_to(CONFIRM_PAGE);

    Ok((user, guarded))
}

/// Starts the confirmation as the form of the page does.
async fn confirm(app: &Application, session: &TestResponse) -> TestResponse {
    app.post("/auth/oidc/confirm")
        .with_cookies_from(session)
        .form([("return", "/settings/security")])
        .await
}

fn errors(response: &TestResponse) -> String {
    response.session("errors").map(ToString::to_string).unwrap_or_default()
}

#[laravel::test(app = on)]
async fn the_provider_confirms_and_the_user_comes_back(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, guarded) = ada(&app, &provider).await?;

    app.get("/user/confirm-password")
        .with_cookies_from(&guarded)
        .await
        .assert_inertia()
        .equals("canUsePassword", false)
        .equals("canUseSso", true);

    let start = confirm(&app, &guarded).await;
    let query = authorize_query(&start);
    assert_eq!(find(&query, "prompt"), "login");
    assert_eq!(find(&query, "max_age"), "0");

    let now = laravel::now().timestamp().as_second();
    let (response, _) = provider.come_back(&app, &start, &json!({ "auth_time": now })).await;
    response
        .assert_redirect_to("/settings/security")
        .assert_authenticated_as(&user);
    assert!(response.session(CONFIRMED_AT).is_some());

    Ok(())
}

#[laravel::test(app = on)]
async fn another_identity_does_not_confirm(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, guarded) = ada(&app, &provider).await?;
    let other = member(
        &app::models::Organization::query().first().await?.unwrap(),
        "eve@example.com",
        Role::Owner,
    )
    .await?;
    identity(&other, "eve-2").await?;

    for claims in [
        // The identity of another user, a new identity with the same email, and an unknown person.
        json!({ "sub": "eve-2", "email": "eve@example.com" }),
        json!({ "sub": "new-3" }),
        json!({ "sub": "new-4", "email": "new@example.com" }),
    ] {
        let start = confirm(&app, &guarded).await;
        let mut claims = claims;
        claims["auth_time"] = json!(laravel::now().timestamp().as_second());
        let (refused, _) = provider.come_back(&app, &start, &claims).await;

        refused.assert_redirect_to(CONFIRM_PAGE).assert_authenticated_as(&user);
        assert_eq!(refused.session(CONFIRMED_AT), None, "{claims}");
        assert!(errors(&refused).contains("another account"), "{}", errors(&refused));
    }

    assert_eq!(UserIdentity::query().count().await?, 2);

    Ok(())
}

#[laravel::test(app = on)]
async fn an_old_login_at_the_provider_does_not_confirm(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = confirm(&app, &guarded).await;
    let old = laravel::now().timestamp().as_second() - 3600;

    let (refused, _) = provider.come_back(&app, &start, &json!({ "auth_time": old })).await;

    refused.assert_redirect_to(CONFIRM_PAGE);
    assert_eq!(refused.session(CONFIRMED_AT), None);
    assert!(
        errors(&refused).contains("did not ask you to log in again. Log out there, then try again."),
        "{}",
        errors(&refused)
    );

    Ok(())
}

/// With no `auth_time`, nothing shows that the provider asked for the password again.
#[laravel::test(app = on)]
async fn a_token_with_no_login_time_does_not_confirm(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = confirm(&app, &guarded).await;

    let (refused, _) = provider.come_back(&app, &start, &json!({})).await;

    refused.assert_redirect_to(CONFIRM_PAGE);
    assert_eq!(refused.session(CONFIRMED_AT), None);
    let text = errors(&refused);
    assert!(text.contains("auth_time") && text.contains("docs/sso.md"), "{text}");

    Ok(())
}

/// Google sends no `auth_time`, and it does not document `prompt=login` or `max_age`.
#[laravel::test(app = google)]
async fn google_confirms_with_the_choice_of_the_account(app: Application) -> laravel::Result<()> {
    let provider = Provider::with_issuer(GOOGLE);
    member(&organization().await?, EMAIL, Role::Member).await?;
    let session = provider.log_in(&app, &json!({ "iss": GOOGLE })).await;
    let start = app.post("/auth/oidc/confirm").with_cookies_from(&session).await;
    let query = authorize_query(&start);
    assert_eq!(find(&query, "prompt"), "select_account");
    assert_eq!(find(&query, "max_age"), "");

    let (confirmed, _) = provider.come_back(&app, &start, &json!({ "iss": GOOGLE })).await;
    assert!(confirmed.session(CONFIRMED_AT).is_some());

    Ok(())
}

/// A login callback must not count as a confirmation, and the reverse.
#[laravel::test(app = on)]
async fn a_confirmation_never_logs_a_guest_in(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = confirm(&app, &guarded).await;
    let out = app.post("/logout").with_cookies_from(&start).await;
    out.assert_guest();

    let query = authorize_query(&start);
    let response = app
        .get(format!("/auth/oidc/callback?code=x&state={}", find(&query, "state")))
        .with_cookies_from(&out)
        .await;
    crate::provider::failure(&app, &response).await;
    drop(provider);

    Ok(())
}

/// A user with an open session from before single sign-on has no identity yet.
#[laravel::test(app = on)]
async fn the_first_confirmation_links_with_the_rules_of_a_login(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, guarded) = ada(&app, &provider).await?;
    UserIdentity::query()
        .filter(UserIdentity::user_id.eq(user.id))
        .delete()
        .await?;

    let start = confirm(&app, &guarded).await;
    let (refused, _) = provider
        .come_back(
            &app,
            &start,
            &json!({ "email_verified": false, "auth_time": laravel::now().timestamp().as_second() }),
        )
        .await;
    assert_eq!(refused.session(CONFIRMED_AT), None);
    assert!(errors(&refused).contains("verified"), "{}", errors(&refused));

    let start = confirm(&app, &guarded).await;
    let now = laravel::now().timestamp().as_second();
    let (confirmed, _) = provider.come_back(&app, &start, &json!({ "auth_time": now })).await;
    confirmed.assert_redirect_to("/settings/security");
    assert!(UserIdentity::exists_for(user.id, ISSUER).await?);

    Ok(())
}

#[laravel::test(app = on)]
async fn a_password_confirms_only_the_instance_owner(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, _) = ada(&app, &provider).await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "secret-password")])
        .await
        .assert_invalid(&["password"]);

    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .is_owner(true)
        .await?;
    let user = User::find_or_fail(user.id).await?;
    app.get("/user/confirm-password")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("canUsePassword", true)
        .equals("canUseSso", true);
    app.post("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "secret-password")])
        .await
        .assert_valid(&["password"]);

    Ok(())
}

#[laravel::test(app = on)]
async fn a_json_request_still_gets_423(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, _) = ada(&app, &provider).await?;

    app.get("/user/two-factor-qr-code")
        .acting_as(&user)
        .header("accept", "application/json")
        .await
        .assert_status(423);

    Ok(())
}

/// With `max_age=0`, Microsoft Entra ID gives a token that expired.
#[laravel::test(app = microsoft)]
async fn microsoft_gets_no_max_age(app: Application) -> laravel::Result<()> {
    let _provider =
        Provider::with_issuer("https://login.microsoftonline.com/11111111-2222-3333-4444-555555555555/v2.0");
    let user = member(&organization().await?, EMAIL, Role::Member).await?;

    let query = authorize_query(&app.post("/auth/oidc/confirm").acting_as(&user).await);
    assert_eq!(find(&query, "prompt"), "login");
    assert_eq!(find(&query, "max_age"), "");

    Ok(())
}

#[laravel::test(app = on)]
async fn the_delete_of_the_account_needs_a_new_confirmation(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, _) = ada(&app, &provider).await?;
    let now = laravel::now().timestamp().as_second();

    // No confirmation, an old one, and the password of a user who cannot use one.
    for (session, form) in [
        (json!({}), vec![]),
        (json!({ CONFIRMED_AT: now - 301 }), vec![]),
        (json!({}), vec![("password", "secret-password")]),
    ] {
        app.delete("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .with_session(session)
            .form(form)
            .await
            .assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Fprofile&interrupted=1");
    }
    assert!(User::find(user.id).await?.is_some());

    app.delete("/settings/profile")
        .acting_as(&user)
        .with_session(json!({ CONFIRMED_AT: now }))
        .await
        .assert_redirect_to("/")
        .assert_guest();
    assert!(User::find(user.id).await?.is_none());

    Ok(())
}

#[laravel::test(app = on)]
async fn a_new_email_needs_a_new_confirmation(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, _) = ada(&app, &provider).await?;
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .is_owner(true)
        .await?;
    let user = User::find_or_fail(user.id).await?;
    let form = [("name", "Ada"), ("email", "new@example.com")];

    app.patch("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form(form)
        .await
        .assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Fprofile&interrupted=1");
    assert_eq!(User::find_or_fail(user.id).await?.email, EMAIL);

    app.patch("/settings/profile")
        .acting_as(&user)
        .with_session(json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() }))
        .form(form)
        .await
        .assert_redirect_to("/settings/profile");
    assert_eq!(User::find_or_fail(user.id).await?.email, "new@example.com");

    Ok(())
}

/// Another request can save an old copy of the session while the person is at the provider.
#[laravel::test(app = on)]
async fn the_page_to_open_does_not_need_the_session_of_the_first_page(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = confirm(&app, &guarded).await;
    assert_eq!(start.session("url.intended"), None);

    let now = laravel::now().timestamp().as_second();
    let (confirmed, _) = provider.come_back(&app, &start, &json!({ "auth_time": now })).await;
    confirmed.assert_redirect_to("/settings/security");

    for unsafe_url in [
        "//evil.example.com",
        "https://evil.example.com/a",
        "/\\evil.example.com",
    ] {
        let start = app
            .post("/auth/oidc/confirm")
            .with_cookies_from(&guarded)
            .form([("return", unsafe_url)])
            .await;
        let (confirmed, _) = provider.come_back(&app, &start, &json!({ "auth_time": now })).await;
        confirmed.assert_redirect_to("/dashboard");
    }

    Ok(())
}

#[laravel::test(app = on)]
async fn after_an_interrupted_action_a_message_says_that_nothing_changed(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = app
        .post("/auth/oidc/confirm")
        .with_cookies_from(&guarded)
        .form([("return", "/settings/profile"), ("interrupted", "1")])
        .await;
    let now = laravel::now().timestamp().as_second();
    let (confirmed, _) = provider.come_back(&app, &start, &json!({ "auth_time": now })).await;
    confirmed.assert_redirect_to("/settings/profile");

    app.get("/settings/profile")
        .with_cookies_from(&confirmed)
        .await
        .assert_inertia()
        .flash("toast.message", "Nothing changed yet. Do the action again.");

    Ok(())
}

/// The session lost the attempt. The person must not think that the confirmation worked.
#[laravel::test(app = on)]
async fn a_lost_confirmation_goes_back_to_its_page(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, _) = ada(&app, &provider).await?;

    let lost = app.get("/auth/oidc/callback?code=x&state=y").acting_as(&user).await;
    lost.assert_redirect_to("/user/confirm-password");
    assert!(errors(&lost).contains("Confirm again"), "{}", errors(&lost));

    // The back button after a confirmation that worked.
    app.get("/auth/oidc/callback?code=x&state=y")
        .acting_as(&user)
        .with_session(json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() }))
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

/// A user with no identity yet, and another email at the provider.
#[laravel::test(app = on)]
async fn another_email_at_the_first_confirmation_has_its_own_text(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (user, guarded) = ada(&app, &provider).await?;
    UserIdentity::query()
        .filter(UserIdentity::user_id.eq(user.id))
        .delete()
        .await?;
    let now = laravel::now().timestamp().as_second();

    let start = confirm(&app, &guarded).await;
    let (refused, _) = provider
        .come_back(
            &app,
            &start,
            &json!({ "email": "lovelace@example.com", "auth_time": now }),
        )
        .await;

    assert_eq!(refused.session(CONFIRMED_AT), None);
    let text = errors(&refused);
    assert!(text.contains("is not the email of your Mothtrap account"), "{text}");
    assert!(text.contains("person who installed Mothtrap"), "{text}");
    assert_eq!(UserIdentity::query().count().await?, 0);

    Ok(())
}
