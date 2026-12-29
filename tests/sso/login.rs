//! Who can log in, and the checks of each login.

use app::models::{OrganizationUser, Role, User, UserIdentity};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::provider::{
    CODE, EMAIL, ISSUER, Provider, SECRET, authorize_query, discovery, failure, find, identity, invite, member, on,
    organization, with, with_domain,
};

const TENANT: &str = "11111111-2222-3333-4444-555555555555";

fn incomplete() -> Application {
    app::testing::configure()
        .with_envs([("OIDC_ISSUER", ISSUER), ("OIDC_CLIENT_ID", "mothtrap")])
        .create()
}

fn microsoft() -> Application {
    with(&[(
        "OIDC_ISSUER",
        "https://login.microsoftonline.com/11111111-2222-3333-4444-555555555555/v2.0",
    )])
}

/// An id and a secret with the characters that the form encoding changes.
fn special_client() -> Application {
    with(&[
        ("OIDC_CLIENT_ID", "moth:trap/1"),
        ("OIDC_CLIENT_SECRET", "a:b+c/d %~\u{e9}"),
    ])
}

/// The one request to the token endpoint.
fn token_request(provider: &Provider) -> client::Request {
    let mut sent = provider.http.sent();
    sent.retain(|request| request.url() == "https://id.example.com/token");
    assert_eq!(sent.len(), 1, "one exchange of the code");

    sent.remove(0)
}

async fn users() -> laravel::Result<u64> {
    User::query().count().await
}

#[laravel::test(app = on)]
async fn the_redirect_has_the_state_the_nonce_and_the_callback_of_app_url(app: Application) -> laravel::Result<()> {
    let _provider = Provider::start();
    let start = app.get("/auth/oidc/redirect").await;
    let query = authorize_query(&start);

    assert_eq!(find(&query, "client_id"), "mothtrap");
    assert_eq!(find(&query, "redirect_uri"), "http://localhost/auth/oidc/callback");
    assert_eq!(find(&query, "scope"), "openid profile email");
    assert_eq!(find(&query, "code_challenge_method"), "S256");
    assert_eq!(find(&query, "nonce").len(), 40);
    assert_ne!(find(&query, "state"), "");
    // Only a confirmation asks for the password again.
    assert_eq!(find(&query, "prompt"), "");

    Ok(())
}

/// RFC 6749, section 2.3.1: the id and the secret are form-encoded, and then they go in the header.
#[laravel::test(app = special_client)]
async fn the_header_holds_the_client_when_the_provider_takes_it(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    let encoded = STANDARD.encode("moth%3Atrap%2F1:a%3Ab%2Bc%2Fd+%25%7E%C3%A9");

    // OpenID Connect Discovery: with no list, the method is `client_secret_basic`.
    for methods in [&[][..], &["client_secret_post", "client_secret_basic"][..]] {
        let provider = if methods.is_empty() {
            Provider::start()
        } else {
            Provider::with_methods(methods)
        };
        provider
            .log_in(&app, &json!({ "aud": "moth:trap/1" }))
            .await
            .assert_authenticated_as(&user);

        let request = token_request(&provider);
        assert_eq!(
            request.header("authorization"),
            Some(format!("Basic {encoded}").as_str())
        );
        assert_eq!(request.data()["client_id"], json!(null));
        assert_eq!(request.data()["client_secret"], json!(null));
        assert_eq!(request.data()["code"], CODE);
        app.travel(61.minutes());
    }

    Ok(())
}

#[laravel::test(app = on)]
async fn the_form_holds_the_client_when_the_provider_refuses_the_header(app: Application) -> laravel::Result<()> {
    let provider = Provider::with_methods(&["client_secret_post", "private_key_jwt"]);
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    let request = token_request(&provider);
    assert_eq!(request.header("authorization"), None);
    assert_eq!(request.data()["client_id"], "mothtrap");
    assert_eq!(request.data()["client_secret"], SECRET);

    Ok(())
}

/// PKCE (RFC 7636): the verifier of the token request is the origin of the challenge.
#[laravel::test(app = on)]
async fn the_code_works_only_with_the_verifier_of_the_session(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    organization().await?;
    let start = app.get("/auth/oidc/redirect").await;
    let (_, query) = provider.come_back(&app, &start, &json!({})).await;

    let data = token_request(&provider).data();
    let verifier = data["code_verifier"].as_str().unwrap();
    assert!(verifier.len() >= 43);
    assert_eq!(
        find(&query, "code_challenge"),
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
    );
    assert_eq!(data["grant_type"], "authorization_code");
    assert_eq!(data["redirect_uri"], "http://localhost/auth/oidc/callback");

    Ok(())
}

#[laravel::test(app = on)]
async fn each_fault_of_the_token_endpoint_has_a_page(app: Application) -> laravel::Result<()> {
    organization().await?;

    for (answer, text) in [
        (client::response().status(503).body("busy"), "does not answer"),
        (
            client::response()
                .status(302)
                .header("location", "https://evil.example.com"),
            "mothtrap doctor",
        ),
        (
            client::response().status(400).json(json!({ "error": "invalid_grant" })),
            "too long",
        ),
        (client::response().body("<html>"), "mothtrap doctor"),
        (client::response().body("x".repeat(2_000_000)), "mothtrap doctor"),
        (
            client::response().json(json!({ "access_token": "a" })),
            "mothtrap doctor",
        ),
        (client::response().json(json!({ "id_token": "a.b" })), "mothtrap doctor"),
        (
            client::response().json(json!({ "id_token": "a.e30.b.c" })),
            "mothtrap doctor",
        ),
    ] {
        let http = client::fake()
            .with("*/.well-known/openid-configuration", discovery(ISSUER))
            .with("id.example.com/token", answer);
        let start = app.get("/auth/oidc/redirect").await;
        let state = find(&authorize_query(&start), "state");
        let refused = app
            .get(format!("/auth/oidc/callback?code=x&state={state}"))
            .with_cookies_from(&start)
            .await;

        let message = failure(&app, &refused).await;
        assert!(message.contains(text), "{message}");
        http.assert_not_sent(|request| request.url().contains("evil.example.com"));
    }

    Ok(())
}

/// The answer of the provider has no code and no `access_denied`.
#[laravel::test(app = on)]
async fn an_answer_with_no_code_sends_no_secret(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    organization().await?;

    for (answer, text) in [
        ("", "mothtrap doctor"),
        ("error=invalid_scope&error_description=no", "mothtrap doctor"),
        ("error=temporarily_unavailable", "does not answer"),
    ] {
        let start = app.get("/auth/oidc/redirect").await;
        let state = find(&authorize_query(&start), "state");
        let refused = app
            .get(format!("/auth/oidc/callback?{answer}&state={state}"))
            .with_cookies_from(&start)
            .await;
        let message = failure(&app, &refused).await;
        assert!(message.contains(text), "{message}");
    }
    provider
        .http
        .assert_not_sent(|request| request.url().contains("/token"));

    Ok(())
}

#[laravel::test]
async fn with_no_variables_there_is_no_login(app: Application) -> laravel::Result<()> {
    member(&organization().await?, EMAIL, Role::Member).await?;

    app.get("/auth/oidc/redirect").await.assert_not_found();
    app.get("/login").await.assert_inertia().equals("ssoUrl", json!(null));

    Ok(())
}

#[laravel::test(app = incomplete)]
async fn with_two_variables_the_password_login_stays(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;

    app.get("/auth/oidc/redirect").await.assert_not_found();
    app.get("/login").await.assert_inertia().equals("ssoUrl", json!(null));
    app.post("/login")
        .form([("email", EMAIL), ("password", "secret-password")])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test(app = on)]
async fn a_known_identity_logs_in_with_another_email(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, "old@example.com", Role::Member).await?;
    let other = member(&organization, EMAIL, Role::Owner).await?;
    identity(&user, "ada-1").await?;

    let response = provider.log_in(&app, &json!({})).await;
    response.assert_redirect_to("/dashboard").assert_authenticated_as(&user);

    // The provider did not verify the email, and the identity is enough.
    provider
        .log_in(&app, &json!({ "email_verified": false }))
        .await
        .assert_authenticated_as(&user);

    let found = UserIdentity::find_by_subject(ISSUER, "ada-1").await?.unwrap();
    assert!(found.last_login_at.is_some());
    assert!(!UserIdentity::exists_for(other.id, ISSUER).await?);

    Ok(())
}

#[laravel::test(app = on)]
async fn a_verified_email_links_to_the_user_one_time(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, "Ada@Example.com", Role::Admin).await?;

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);
    assert!(UserIdentity::exists_for(user.id, ISSUER).await?);
    assert_eq!(users().await?, 1);
    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Admin)
    );

    // Another person at the provider got the same email.
    let refused = provider.log_in(&app, &json!({ "sub": "eve-2" })).await;
    assert!(
        failure(&app, &refused)
            .await
            .contains("belongs to another account at the identity provider")
    );
    assert_eq!(UserIdentity::query().count().await?, 1);

    Ok(())
}

/// A member can change the email to the address of another person. Mothtrap did not verify it, so
/// the login of that person must not open the account of the member.
#[laravel::test(app = with_domain)]
async fn an_email_that_mothtrap_did_not_verify_does_not_link(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .email_verified_at(None::<laravel::time::Timestamp>)
        .await?;
    invite(&organization, "token", EMAIL, Role::Admin).await?;

    let refused = provider.log_in(&app, &json!({})).await;

    assert!(
        failure(&app, &refused)
            .await
            .contains("nobody verified the email in Mothtrap")
    );
    assert_eq!(UserIdentity::query().count().await?, 0);
    assert_eq!(users().await?, 1);

    Ok(())
}

#[laravel::test(app = with_domain)]
async fn an_email_that_the_provider_did_not_verify_does_nothing(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    member(&organization, EMAIL, Role::Owner).await?;
    invite(&organization, "token", "new@example.com", Role::Admin).await?;

    for claims in [
        json!({ "email_verified": false }),
        json!({ "email_verified": false, "email": "new@example.com" }),
        json!({ "email_verified": false, "email": "domain@example.com" }),
        // No claim, and the user info has none.
        json!({ "email_verified": null }),
        json!({ "email": null, "email_verified": null }),
    ] {
        let refused = provider.log_in(&app, &claims).await;
        assert!(failure(&app, &refused).await.contains("verified"), "{claims}");
    }

    assert_eq!(users().await?, 1);
    assert_eq!(UserIdentity::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = on)]
async fn an_invitation_makes_the_user_with_its_role(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    invite(&organization, "token", "Ada@example.com", Role::Admin).await?;

    provider.log_in(&app, &json!({})).await.assert_redirect_to("/projects");

    let user = User::query().first().await?.unwrap();
    assert_eq!(user.name, "Ada Example");
    assert!(!user.is_owner);
    assert!(user.email_verified_at.is_some());
    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Admin)
    );
    assert!(UserIdentity::exists_for(user.id, ISSUER).await?);

    Ok(())
}

#[laravel::test(app = on)]
async fn an_old_invitation_makes_no_user(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    invite(&organization, "token", EMAIL, Role::Admin).await?;
    app.travel(8.days());

    let refused = provider.log_in(&app, &json!({})).await;

    assert_eq!(failure(&app, &refused).await, "Ask an admin of Acme for an invitation.");
    assert_eq!(users().await?, 0);

    Ok(())
}

#[laravel::test(app = with_domain)]
async fn an_allowed_domain_makes_a_member(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;

    provider
        .log_in(&app, &json!({ "email": "Ada@EXAMPLE.com", "name": null }))
        .await
        .assert_redirect_to("/dashboard");

    let user = User::query().first().await?.unwrap();
    assert_eq!((user.email.as_str(), user.name.as_str()), (EMAIL, "ada"));
    assert!(!user.is_owner);
    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Member)
    );

    Ok(())
}

#[laravel::test(app = with_domain)]
async fn a_domain_is_compared_in_full(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    organization().await?;

    for email in [
        "eve@evil-example.com",
        "eve@sub.example.com",
        "eve@example.com.evil.test",
        "\"eve@example.com\"@evil.test",
        "eve@example.co",
    ] {
        let refused = provider.log_in(&app, &json!({ "email": email })).await;
        assert_eq!(
            failure(&app, &refused).await,
            "Ask an admin of Acme for an invitation.",
            "{email}"
        );
    }

    assert_eq!(users().await?, 0);

    Ok(())
}

/// The setup page stays the only way to make the first owner.
#[laravel::test(app = with_domain)]
async fn before_the_setup_nobody_logs_in(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();

    let refused = provider.log_in(&app, &json!({})).await;
    refused.assert_redirect_to("/auth/oidc/failed");
    assert_eq!(users().await?, 0);
    app.get("/login").await.assert_redirect_to("/setup");

    Ok(())
}

#[laravel::test(app = microsoft)]
async fn microsoft_needs_the_tenant_of_the_issuer(app: Application) -> laravel::Result<()> {
    let issuer = format!("https://login.microsoftonline.com/{TENANT}/v2.0");
    let provider = Provider::with_issuer(&issuer);
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;

    for tid in [json!(null), json!("99999999-2222-3333-4444-555555555555")] {
        let refused = provider
            .log_in(&app, &json!({ "iss": issuer, "email_verified": null, "tid": tid }))
            .await;
        failure(&app, &refused).await;
    }

    provider
        .log_in(&app, &json!({ "iss": issuer, "email_verified": null, "tid": TENANT }))
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

/// Okta sends `email_verified` only from the user info endpoint in the code flow.
#[laravel::test(app = on)]
async fn the_user_info_gives_a_missing_claim(app: Application) -> laravel::Result<()> {
    let provider = Provider::start().with_user_info("ada-1");
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    provider
        .log_in(&app, &json!({ "email": null, "email_verified": null }))
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test(app = on)]
async fn the_user_info_of_another_person_does_not_count(app: Application) -> laravel::Result<()> {
    let provider = Provider::start().with_user_info("eve-2");
    let organization = organization().await?;
    member(&organization, EMAIL, Role::Member).await?;

    let refused = provider
        .log_in(&app, &json!({ "email": null, "email_verified": null }))
        .await;
    failure(&app, &refused).await;

    Ok(())
}

#[laravel::test(app = on)]
async fn a_token_with_a_wrong_claim_logs_nobody_in(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    identity(&user, "ada-1").await?;

    for claims in [
        json!({ "nonce": "another" }),
        json!({ "nonce": null }),
        json!({ "iss": "https://evil.example.com" }),
        json!({ "aud": "another-app" }),
        json!({ "aud": null }),
        json!({ "aud": [] }),
        json!({ "aud": ["mothtrap", "another-app"] }),
        json!({ "azp": "another-app" }),
        json!({ "exp": 1 }),
        json!({ "iat": 9_999_999_999_i64 }),
        json!({ "sub": null }),
    ] {
        let refused = provider.log_in(&app, &claims).await;
        let text = failure(&app, &refused).await;
        assert!(text.contains("mothtrap doctor"), "{claims}: {text}");
    }

    Ok(())
}

#[laravel::test(app = on)]
async fn the_state_is_of_this_session_and_works_one_time(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    let start = app.get("/auth/oidc/redirect").await;
    let (first, query) = provider.come_back(&app, &start, &json!({})).await;
    first.assert_authenticated_as(&user);
    let callback = format!("/auth/oidc/callback?code=x&state={}", find(&query, "state"));

    // Another browser with the URL of the callback, as in a login CSRF attack.
    let other = app.get(&callback).await;
    assert!(failure(&app, &other).await.contains("too long"));

    // A wrong state.
    let start = app.get("/auth/oidc/redirect").await;
    let wrong = app
        .get("/auth/oidc/callback?code=x&state=wrong")
        .with_cookies_from(&start)
        .await;
    failure(&app, &wrong).await;

    // The back button of a logged-in user. It can also be a confirmation that the session lost.
    app.get(&callback)
        .with_cookies_from(&first)
        .await
        .assert_redirect_to("/user/confirm-password");

    Ok(())
}

#[laravel::test(app = on)]
async fn an_attempt_ends_after_30_minutes(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    member(&organization, EMAIL, Role::Member).await?;
    let start = app.get("/auth/oidc/redirect").await;
    app.travel(31.minutes());

    let (refused, _) = provider.come_back(&app, &start, &json!({})).await;
    assert!(failure(&app, &refused).await.contains("too long"));

    Ok(())
}

#[laravel::test(app = on)]
async fn a_login_changes_the_session_id_and_returns_to_a_page_of_this_host(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    member(&organization, EMAIL, Role::Member).await?;

    let guest = app.get("/projects?page=2").await;
    guest.assert_redirect_to("/login");
    let start = app.get("/auth/oidc/redirect").with_cookies_from(&guest).await;
    let (response, _) = provider.come_back(&app, &start, &json!({})).await;
    response.assert_redirect_to("/projects?page=2");

    for intended in [
        "https://evil.example.com/a",
        "//evil.example.com",
        "/\\evil.example.com",
    ] {
        let start = app
            .get("/auth/oidc/redirect")
            .with_session(json!({ "url.intended": intended }))
            .await;
        let (response, _) = provider.come_back(&app, &start, &json!({})).await;
        response.assert_redirect_to("/dashboard");
    }

    Ok(())
}

#[laravel::test(app = on)]
async fn two_factor_authentication_still_asks_for_the_code(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .two_factor_secret(Some("secret".to_owned()))
        .two_factor_confirmed_at(Some(laravel::now()))
        .await?;

    let response = provider.log_in(&app, &json!({})).await;

    response.assert_redirect_to("/two-factor-challenge").assert_guest();
    assert_eq!(response.session("login.id"), Some(&json!(user.id)));

    Ok(())
}

#[laravel::test(app = on)]
async fn a_canceled_login_says_so(app: Application) -> laravel::Result<()> {
    let _provider = Provider::start();
    organization().await?;
    let start = app.get("/auth/oidc/redirect").await;
    let state = find(&authorize_query(&start), "state");

    let refused = app
        .get(format!("/auth/oidc/callback?error=access_denied&state={state}"))
        .with_cookies_from(&start)
        .await;

    assert!(failure(&app, &refused).await.contains("canceled"));

    Ok(())
}

#[laravel::test(app = on)]
async fn a_provider_that_is_down_shows_a_page_and_not_a_500(app: Application) -> laravel::Result<()> {
    organization().await?;

    for (answer, text) in [
        (client::response().status(503), "does not answer"),
        (client::response().status(404), "mothtrap doctor"),
        (client::response().body("<html>"), "mothtrap doctor"),
        (client::response().body("x".repeat(300_000)), "mothtrap doctor"),
        (
            client::response().json(discovery("https://other.example.com")),
            "mothtrap doctor",
        ),
    ] {
        let _http = client::fake().with("*/.well-known/openid-configuration", answer);
        let refused = app.get("/auth/oidc/redirect").await;
        let message = failure(&app, &refused).await;
        assert!(message.contains(text), "{message}");
        app.travel(10.seconds());
    }

    let _http = client::fake().with("*/.well-known/openid-configuration", client::failed_connection());
    let refused = app.get("/auth/oidc/redirect").await;
    assert!(failure(&app, &refused).await.contains("does not answer"));

    Ok(())
}

#[laravel::test(app = on)]
async fn the_discovery_document_stays_in_the_memory(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();

    for _ in 0..3 {
        app.get("/auth/oidc/redirect").await;
    }
    provider.http.assert_sent_count(1);

    app.travel(61.minutes());
    app.get("/auth/oidc/redirect").await;
    provider.http.assert_sent_count(2);

    Ok(())
}

#[laravel::test(app = on)]
async fn a_token_endpoint_that_refuses_the_client_is_a_fault(app: Application) -> laravel::Result<()> {
    organization().await?;
    let http = client::fake()
        .with("*/.well-known/openid-configuration", discovery(ISSUER))
        .with(
            "id.example.com/token",
            client::response()
                .status(401)
                .json(json!({ "error": "invalid_client", "error_description": SECRET })),
        );
    let start = app.get("/auth/oidc/redirect").await;
    let state = find(&authorize_query(&start), "state");

    let refused = app
        .get(format!("/auth/oidc/callback?code=x&state={state}"))
        .with_cookies_from(&start)
        .await;

    assert!(failure(&app, &refused).await.contains("mothtrap doctor"));
    http.assert_sent(|request| request.url() == "https://id.example.com/token");

    Ok(())
}

/// The identity goes with the user, so a new user with the same person starts from zero.
#[laravel::test(app = on)]
async fn the_delete_of_a_user_deletes_the_identity(_app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: EMAIL }).await?;
    identity(&user, "ada-1").await?;

    User::query().filter(User::id.eq(user.id)).delete().await?;

    assert_eq!(UserIdentity::query().count().await?, 0);

    Ok(())
}

/// The page has the button "Log in with another account", so the text names both ways.
#[laravel::test(app = on)]
async fn the_text_of_an_email_with_no_proof_agrees_with_its_button(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();

    let refused = provider.log_in(&app, &json!({ "email_verified": false })).await;
    let message = failure(&app, &refused).await;

    for part in [
        "Verify your email there",
        "another account",
        "person who installed Mothtrap",
    ] {
        assert!(message.contains(part), "{message}");
    }

    Ok(())
}

/// The provider has an open session, so it gives the same person again with no question.
#[laravel::test(app = on)]
async fn a_refused_person_can_use_another_account(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    organization().await?;

    for (claims, other, prompt) in [
        (json!({}), true, "login"),
        (json!({ "email_verified": false }), true, "login"),
        (json!({ "nonce": "wrong" }), false, ""),
    ] {
        let refused = provider.log_in(&app, &claims).await;
        let page = app.get("/auth/oidc/failed").with_cookies_from(&refused).await;
        let inertia = page.assert_inertia();
        inertia.equals("needsOtherAccount", other);
        // Keycloak shows the last person again, with a small button to start again.
        let hint = inertia.prop("accountHint").and_then(Value::as_str);
        assert_eq!(hint.is_some_and(|hint| hint.contains("log out there")), other);
        let url = inertia.prop("loginUrl").and_then(Value::as_str).unwrap().to_owned();

        let again = app
            .get(url.strip_prefix("http://localhost").unwrap())
            .with_cookies_from(&refused)
            .await;
        assert_eq!(find(&authorize_query(&again), "prompt"), prompt, "{claims}");
    }

    Ok(())
}

#[laravel::test(app = microsoft)]
async fn microsoft_shows_the_choice_of_the_account(app: Application) -> laravel::Result<()> {
    let issuer = format!("https://login.microsoftonline.com/{TENANT}/v2.0");
    let provider = Provider::with_issuer(&issuer);

    let start = app.get("/auth/oidc/redirect?account=other").await;
    assert_eq!(find(&authorize_query(&start), "prompt"), "select_account");

    let refused = provider.log_in(&app, &json!({ "iss": issuer })).await;
    app.get("/auth/oidc/failed")
        .with_cookies_from(&refused)
        .await
        .assert_inertia()
        .equals("needsOtherAccount", true)
        .equals("accountHint", Value::Null);

    Ok(())
}

/// The person has two accounts at the provider, and only one has the invitation.
#[laravel::test(app = with_domain)]
async fn an_invitation_for_another_email_makes_no_account(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    invite(&organization, "token", "Lovelace@example.com", Role::Admin).await?;

    let start = app.post("/invitations/token").await;
    let (refused, _) = provider.come_back(&app, &start, &json!({})).await;
    let page = app.get("/auth/oidc/failed").with_cookies_from(&refused).await;
    page.assert_inertia()
        .equals("title", "This invitation is for another email address")
        .equals("needsOtherAccount", true);
    assert_eq!(users().await?, 0);

    // The next try keeps the invitation, so the wrong account is refused again.
    let retry = "/auth/oidc/redirect?retry=1&account=other";
    let start = app.get(retry).with_cookies_from(&refused).await;
    let (refused, _) = provider.come_back(&app, &start, &json!({})).await;
    refused.assert_redirect_to("/auth/oidc/failed");
    assert_eq!(users().await?, 0);

    let start = app.get(retry).with_cookies_from(&refused).await;
    let (joined, _) = provider
        .come_back(
            &app,
            &start,
            &json!({ "sub": "lovelace-1", "email": "lovelace@example.com" }),
        )
        .await;
    joined.assert_redirect_to("/projects");
    let user = User::query().first().await?.unwrap();
    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Admin)
    );

    // A person with no invitation page still comes in with the domain.
    provider.log_in(&app, &json!({})).await.assert_redirect_to("/dashboard");
    assert_eq!(users().await?, 2);

    Ok(())
}
