//! The confirmation of a logged-in user with the identity provider.

use app::models::{Role, User, UserIdentity};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::provider::{EMAIL, ISSUER, Provider, authorize_query, find, identity, member, on, organization, with};

const CONFIRMED_AT: &str = "auth.password_confirmed_at";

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
    guarded.assert_redirect_to("/user/confirm-password");

    Ok((user, guarded))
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

    let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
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
        let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
        let (refused, _) = provider.come_back(&app, &start, &claims).await;

        refused
            .assert_redirect_to("/user/confirm-password")
            .assert_authenticated_as(&user);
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
    let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
    let old = laravel::now().timestamp().as_second() - 3600;

    let (refused, _) = provider.come_back(&app, &start, &json!({ "auth_time": old })).await;

    refused.assert_redirect_to("/user/confirm-password");
    assert_eq!(refused.session(CONFIRMED_AT), None);

    Ok(())
}

/// A login callback must not count as a confirmation, and the reverse.
#[laravel::test(app = on)]
async fn a_confirmation_never_logs_a_guest_in(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let (_, guarded) = ada(&app, &provider).await?;
    let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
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

    let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
    let (refused, _) = provider
        .come_back(&app, &start, &json!({ "email_verified": false }))
        .await;
    assert_eq!(refused.session(CONFIRMED_AT), None);
    assert!(errors(&refused).contains("verified"), "{}", errors(&refused));

    let start = app.post("/auth/oidc/confirm").with_cookies_from(&guarded).await;
    let (confirmed, _) = provider.come_back(&app, &start, &json!({})).await;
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
            .assert_redirect_to("/user/confirm-password");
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
    let form = [("name", "Ada"), ("email", "new@example.com")];

    app.patch("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form(form)
        .await
        .assert_redirect_to("/user/confirm-password");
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
