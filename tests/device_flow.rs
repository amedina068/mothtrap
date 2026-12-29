//! The device login of the client CLI, after the OAuth 2.0 device authorization grant (RFC 8628):
//! `POST /api/v1/auth/device`, `POST /api/v1/auth/token` and the approval page `/device`.
//!
//! The CLI asks for a device code and a user code. The user opens `/device`, checks the user code
//! and approves or denies. The CLI polls the token route and gets a product token one time.

use app::actions::device_authorizations;
use app::models::{DeviceAuthorization, DeviceAuthorizationStatus, PersonalAccessToken, User};
use app::services::api_tokens::{self, INSTANCE_ADMIN};
use app::services::password_confirmation::CONFIRMED_AT;
use std::net::IpAddr;

use laravel::auth::ResetPasswordEmail;
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const DEVICE: &str = "/api/v1/auth/device";
const TOKEN: &str = "/api/v1/auth/token";
const PAGE: &str = "/device";
const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";
const BAD_CODE: &str = "This code is not valid or it expired. Start the login again in the terminal.";

fn confirmed() -> Value {
    json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() })
}

/// A started login: the answer of `POST /api/v1/auth/device`.
struct Login {
    device_code: String,
    user_code: String,
}

async fn start(app: &Application, abilities: Value) -> Login {
    let response = app
        .post(DEVICE)
        .json(json!({ "client_name": "mothtrap-cli on laptop", "abilities": abilities }))
        .await;
    response.assert_ok();
    let body: Value = response.json();

    Login {
        device_code: body["device_code"].as_str().expect("a device code").to_owned(),
        user_code: body["user_code"].as_str().expect("a user code").to_owned(),
    }
}

/// Polls the token route and returns the status and the body.
async fn poll(app: &Application, device_code: &str) -> (u16, Value) {
    let response = app
        .post(TOKEN)
        .json(json!({ "grant_type": GRANT_TYPE, "device_code": device_code }))
        .await;

    (response.status().as_u16(), response.json())
}

async fn assert_poll_error(app: &Application, device_code: &str, error: &str) {
    let (status, body) = poll(app, device_code).await;

    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"], error, "{body}");
    assert!(body["error_description"].is_string(), "{body}");
}

async fn approve(app: &Application, user: &User, user_code: &str, expiry: &str) {
    app.put(PAGE)
        .acting_as(user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", user_code), ("expiry", expiry)])
        .await
        .assert_redirect_to(PAGE);
}

fn error_of(response: &TestResponse) -> String {
    let body: Value = response.json();

    body["error"].as_str().unwrap_or_default().to_owned()
}

async fn tokens_of(user: &User) -> laravel::Result<Vec<PersonalAccessToken>> {
    PersonalAccessToken::query()
        .filter(
            PersonalAccessToken::tokenable_type.eq(api_tokens::USER_TYPE)
                & PersonalAccessToken::tokenable_id.eq(user.id.get()),
        )
        .get()
        .await
}

async fn authorizations() -> laravel::Result<Vec<DeviceAuthorization>> {
    DeviceAuthorization::query().get().await
}

#[laravel::test]
async fn the_full_flow_gives_a_token_that_works_on_me(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app
        .post(DEVICE)
        .json(json!({ "client_name": "mothtrap-cli on laptop", "abilities": ["issues:write"] }))
        .await;
    response
        .assert_ok()
        .assert_header_present("mothtrap-version")
        .assert_header("cache-control", "no-store");
    let body: Value = response.json();
    let device_code = body["device_code"].as_str().expect("a device code").to_owned();
    let user_code = body["user_code"].as_str().expect("a user code").to_owned();
    assert!(device_code.len() >= 40, "the device code is long: {device_code}");
    assert_eq!(user_code.len(), 9, "the user code has the form ABCD-EFGH: {user_code}");
    assert_eq!(&user_code[4..5], "-");
    assert!(
        user_code
            .chars()
            .filter(|character| *character != '-')
            .all(|character| "BCDFGHJKLMNPQRSTVWXZ".contains(character)),
        "no ambiguous characters: {user_code}"
    );
    assert_eq!(body["verification_uri"], "http://localhost/device");
    assert_eq!(
        body["verification_uri_complete"],
        format!("http://localhost/device?code={user_code}")
    );
    assert_eq!(body["expires_in"], 600);
    assert_eq!(body["interval"], 5);

    // The table keeps only the hash of the device code.
    let stored = authorizations().await?;
    assert_eq!(stored.len(), 1);
    assert_ne!(stored[0].device_code_hash, device_code);
    assert!(!stored[0].device_code_hash.contains(&device_code[16..]));
    assert_eq!(stored[0].status, DeviceAuthorizationStatus::Pending);

    assert_poll_error(&app, &device_code, "authorization_pending").await;

    // The page shows the request for the code, with no secret.
    let page = app
        .get(format!("{PAGE}?code={}", user_code.to_lowercase()))
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    page.assert_ok()
        .assert_inertia()
        .component("settings/Device")
        .equals("code", user_code.as_str())
        .equals("authorization.user_code", user_code.as_str())
        .equals("authorization.client_name", "mothtrap-cli on laptop")
        .equals("authorization.abilities", json!(["issues:read", "issues:write"]))
        .has("authorization.expires_at")
        .equals("error", json!(null))
        .equals("expiries", json!(["7d", "30d", "90d", "180d", "365d", "never"]))
        .equals("defaultExpiry", "90d")
        .missing("authorization.device_code")
        .missing("authorization.id");
    assert!(!page.text().contains(&device_code));

    approve(&app, &user, &user_code, "90d").await;

    app.travel(6.seconds());
    let response = app
        .post(TOKEN)
        .json(json!({ "grant_type": GRANT_TYPE, "device_code": device_code }))
        .await;
    response
        .assert_ok()
        .assert_header("cache-control", "no-store")
        .assert_header_present("mothtrap-version");
    let body: Value = response.json();
    let value = body["access_token"].as_str().expect("the token value").to_owned();
    let tokens = tokens_of(&user).await?;
    assert_eq!(tokens.len(), 1);
    let token = &tokens[0];
    assert!(value.starts_with(&format!("{}|", token.id)));
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["token"]["id"], token.id);
    assert_eq!(body["token"]["name"], "mothtrap-cli on laptop");
    assert_eq!(body["token"]["abilities"], json!(["issues:read", "issues:write"]));
    assert_eq!(
        body["token"]["expires_at"],
        json!(app::support::utc::iso_opt(token.expires_at))
    );
    assert!(body["token"].get("value").is_none());
    let expected = laravel::now().timestamp().checked_add((90 * 24).hours())?;
    let expires_at = token.expires_at.expect("the token expires");
    assert!((expires_at.as_second() - expected.as_second()).abs() < 60);
    let expires_in = body["expires_in"].as_i64().expect("expires_in");
    assert!((expires_in - 90 * 24 * 3600).abs() < 60, "{expires_in}");

    // The token works on `/me`.
    app.get("/api/v1/me")
        .token(&value)
        .await
        .assert_ok()
        .assert_json_path("data.user.id", user.id)
        .assert_json_path("data.token.id", token.id);

    let stored = DeviceAuthorization::find(stored[0].id).await?.expect("the row");
    assert_eq!(stored.status, DeviceAuthorizationStatus::Used);
    assert_eq!(stored.user_id, Some(user.id));
    assert_eq!(stored.token_id, Some(token.id));

    // The code is spent: the next poll gets no second token.
    app.travel(6.seconds());
    assert_poll_error(&app, &device_code, "invalid_grant").await;
    assert_eq!(tokens_of(&user).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_denied_login_gets_access_denied(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    app.delete(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str())])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("settings/Device")
        .flash("device_login.result", "denied")
        .flash("device_login.client_name", "mothtrap-cli on laptop");

    assert_poll_error(&app, &login.device_code, "access_denied").await;
    app.travel(6.seconds());
    assert_poll_error(&app, &login.device_code, "access_denied").await;
    assert!(tokens_of(&user).await?.is_empty());

    // A denied code cannot be approved later.
    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .await
        .assert_invalid(&["user_code"]);

    Ok(())
}

#[laravel::test]
async fn an_expired_code_gets_expired_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    app.travel(601.seconds());

    assert_poll_error(&app, &login.device_code, "expired_token").await;
    app.get(format!("{PAGE}?code={}", login.user_code))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("authorization", json!(null))
        .equals("error", BAD_CODE);
    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .await
        .assert_invalid(&["user_code"]);

    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn an_approved_code_that_expires_before_the_poll_gives_no_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    approve(&app, &user, &login.user_code, "30d").await;
    app.travel(601.seconds());

    assert_poll_error(&app, &login.device_code, "expired_token").await;
    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn polling_faster_than_the_interval_gets_slow_down(app: Application) -> laravel::Result<()> {
    let login = start(&app, json!(["issues:read"])).await;

    assert_poll_error(&app, &login.device_code, "authorization_pending").await;
    assert_poll_error(&app, &login.device_code, "slow_down").await;
    app.travel(3.seconds());
    assert_poll_error(&app, &login.device_code, "slow_down").await;

    // Each poll counts, so the client must wait the interval after the last poll.
    app.travel(5.seconds());
    assert_poll_error(&app, &login.device_code, "authorization_pending").await;

    Ok(())
}

#[laravel::test]
async fn a_spent_code_cannot_be_used_or_approved_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["releases:write"])).await;

    approve(&app, &user, &login.user_code, "7d").await;
    let (status, body) = poll(&app, &login.device_code).await;
    assert_eq!(status, 200, "{body}");

    app.travel(6.seconds());
    assert_poll_error(&app, &login.device_code, "invalid_grant").await;
    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "7d")])
        .await
        .assert_invalid(&["user_code"]);

    assert_eq!(tokens_of(&user).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_token_route_refuses_a_bad_request(app: Application) -> laravel::Result<()> {
    assert_poll_error(&app, "not-a-device-code", "invalid_grant").await;
    assert_poll_error(&app, &"a".repeat(48), "invalid_grant").await;

    let login = start(&app, json!(["issues:read"])).await;
    let mut wrong = login.device_code.clone();
    wrong.pop();
    wrong.push(if login.device_code.ends_with('a') { 'b' } else { 'a' });
    assert_poll_error(&app, &wrong, "invalid_grant").await;

    let response = app.post(TOKEN).json(json!({})).await;
    response.assert_status(400);
    assert_eq!(error_of(&response), "invalid_request");

    let response = app
        .post(TOKEN)
        .json(json!({ "grant_type": "password", "device_code": login.device_code }))
        .await;
    response.assert_status(400);
    assert_eq!(error_of(&response), "unsupported_grant_type");

    // A form body works too, as RFC 8628 sends it.
    let response = app
        .post(TOKEN)
        .form([("grant_type", GRANT_TYPE), ("device_code", login.device_code.as_str())])
        .await;
    response.assert_status(400);
    assert_eq!(error_of(&response), "authorization_pending");

    Ok(())
}

#[laravel::test]
async fn a_wrong_user_code_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    for code in ["BBBB-BBBB", "not+a+code", "AAAA-0000"] {
        app.get(format!("{PAGE}?code={code}"))
            .acting_as(&user)
            .with_session(confirmed())
            .await
            .assert_ok()
            .assert_inertia()
            .equals("authorization", json!(null))
            .equals("error", BAD_CODE);
    }

    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", "BBBB-BBBB"), ("expiry", "90d")])
        .await
        .assert_invalid(&["user_code"])
        .assert_session_missing_input("user_code")
        .assert_session_has_input("expiry", "90d");
    app.delete(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", "BBBB-BBBB")])
        .await
        .assert_invalid(&["user_code"]);

    // The page with no code shows the entry form.
    app.get(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("code", json!(null))
        .equals("authorization", json!(null))
        .equals("error", json!(null));

    assert_poll_error(&app, &login.device_code, "authorization_pending").await;

    Ok(())
}

#[laravel::test]
async fn the_user_code_entry_has_a_brute_force_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    for _ in 0..device_authorizations::CODE_FAILURES.max() {
        app.get(format!("{PAGE}?code=BBBB-BBBB"))
            .acting_as(&user)
            .with_session(confirmed())
            .await
            .assert_inertia()
            .equals("authorization", json!(null));
    }

    // Over the limit, the right code is refused too.
    app.get(format!("{PAGE}?code={}", login.user_code))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("authorization", json!(null))
        .equals("error", "Too many wrong codes. Wait one minute, then try again.");
    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .await
        .assert_invalid(&["user_code"])
        .assert_invalid_messages(&[("user_code", "Too many wrong codes")]);

    // Another user is not blocked.
    app.get(format!("{PAGE}?code={}", login.user_code))
        .acting_as(&other)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("authorization.client_name", "mothtrap-cli on laptop");

    // After one minute the user can try again.
    app.travel(61.seconds());
    app.get(format!("{PAGE}?code={}", login.user_code))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("authorization.client_name", "mothtrap-cli on laptop");

    Ok(())
}

#[laravel::test]
async fn the_device_request_refuses_instance_admin_and_unknown_abilities(app: Application) -> laravel::Result<()> {
    for abilities in [
        json!([INSTANCE_ADMIN]),
        json!([INSTANCE_ADMIN, "issues:read"]),
        json!(["issues:remove"]),
        json!(["*"]),
        json!([]),
    ] {
        let response = app
            .post(DEVICE)
            .json(json!({ "client_name": "cli", "abilities": abilities }))
            .await;
        response.assert_status(400);
        let body: Value = response.json();
        assert_eq!(body["error"], "invalid_scope", "{abilities}: {body}");
    }

    for body in [
        json!({ "abilities": ["issues:read"] }),
        json!({ "client_name": "  ", "abilities": ["issues:read"] }),
        json!({ "client_name": "x".repeat(256) }),
        json!({ "client_name": "cli", "abilities": "issues:read" }),
    ] {
        let response = app.post(DEVICE).json(body.clone()).await;
        response.assert_status(400);
        assert_eq!(error_of(&response), "invalid_request", "{body}");
    }

    assert!(authorizations().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn an_owner_gets_only_product_abilities(app: Application) -> laravel::Result<()> {
    let owner = create!(User::factory() { is_owner: true }).await?;
    let login = start(&app, json!(["projects:read"])).await;

    approve(&app, &owner, &login.user_code, "90d").await;
    let (status, body) = poll(&app, &login.device_code).await;
    assert_eq!(status, 200, "{body}");
    let value = body["access_token"].as_str().expect("the token value");

    let token = api_tokens::authenticate(value).await?.expect("the token works");
    assert!(!token.is_instance_admin());
    assert_eq!(token.abilities, vec!["projects:read".to_owned()]);

    Ok(())
}

#[laravel::test]
async fn the_abilities_default_to_each_product_ability_but_the_delete(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let response = app.post(DEVICE).json(json!({ "client_name": "ci runner" })).await;
    response.assert_ok();
    let body: Value = response.json();
    let user_code = body["user_code"].as_str().expect("a user code");
    let device_code = body["device_code"].as_str().expect("a device code");

    app.get(format!("{PAGE}?code={user_code}"))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("authorization.abilities", json!(api_tokens::default_abilities()));

    approve(&app, &user, user_code, "never").await;
    let (status, body) = poll(&app, device_code).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["token"]["abilities"], json!(api_tokens::default_abilities()));
    assert_eq!(body["token"]["expires_at"], json!(null));
    assert!(body.get("expires_in").is_none(), "{body}");
    assert_eq!(tokens_of(&user).await?[0].expires_at, None);

    Ok(())
}

#[laravel::test]
async fn the_approve_validates_the_expiry(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "2d")])
        .await
        .assert_invalid(&["expiry"]);
    app.put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("expiry", "90d")])
        .await
        .assert_invalid(&["user_code"]);

    assert_poll_error(&app, &login.device_code, "authorization_pending").await;

    Ok(())
}

#[laravel::test]
async fn a_guest_goes_to_the_login_page(app: Application) -> laravel::Result<()> {
    let login = start(&app, json!(["issues:read"])).await;

    app.get(format!("{PAGE}?code={}", login.user_code))
        .await
        .assert_redirect_to("/login");
    app.put(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .await
        .assert_redirect_to("/login");
    app.delete(PAGE)
        .form([("user_code", login.user_code.as_str())])
        .await
        .assert_redirect_to("/login");

    assert_poll_error(&app, &login.device_code, "authorization_pending").await;

    Ok(())
}

#[laravel::test]
async fn the_page_needs_a_verified_email_and_a_recent_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;
    let url = format!("{PAGE}?code={}", login.user_code);

    let guarded = app.get(&url).acting_as(&user).await;
    guarded.assert_redirect_to(format!(
        "/user/confirm-password?return=%2Fdevice%3Fcode%3D{}",
        login.user_code
    ));

    app.put(PAGE)
        .acting_as(&user)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .await
        .assert_redirect_to("/user/confirm-password?interrupted=1");

    let unverified = User::factory().unverified().create().await?;
    app.get(&url)
        .acting_as(&unverified)
        .with_session(confirmed())
        .await
        .assert_redirect_to("/email/verify");

    assert_poll_error(&app, &login.device_code, "authorization_pending").await;

    Ok(())
}

#[laravel::test]
async fn the_page_never_holds_the_device_code_or_the_token_value(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = start(&app, json!(["issues:read"])).await;

    let approved = app
        .put(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .form([("user_code", login.user_code.as_str()), ("expiry", "90d")])
        .follow_redirects()
        .await;
    approved
        .assert_inertia()
        .component("settings/Device")
        .flash("device_login.result", "approved")
        .flash("device_login.client_name", "mothtrap-cli on laptop")
        .missing_flash("api_token");
    assert!(!approved.text().contains(&login.device_code));

    let (_, body) = poll(&app, &login.device_code).await;
    let value = body["access_token"].as_str().expect("the token value").to_owned();
    let token = tokens_of(&user).await?.remove(0);

    for page in [
        app.get(PAGE).acting_as(&user).with_session(confirmed()).await,
        app.get(format!("{PAGE}?code={}", login.user_code))
            .acting_as(&user)
            .with_session(confirmed())
            .await,
        app.get("/settings/tokens")
            .acting_as(&user)
            .with_session(confirmed())
            .await,
    ] {
        let text = page.text();
        assert!(!text.contains(&value));
        assert!(!text.contains(&login.device_code));
        assert!(!text.contains(&token.token));
    }

    Ok(())
}

#[laravel::test]
async fn the_device_route_has_a_rate_limit_by_address(app: Application) -> laravel::Result<()> {
    for _ in 0..device_authorizations::START_LIMIT {
        app.post(DEVICE)
            .with_ip(IpAddr::from([203, 0, 113, 9]))
            .json(json!({ "client_name": "cli" }))
            .await
            .assert_ok();
    }

    app.post(DEVICE)
        .with_ip(IpAddr::from([203, 0, 113, 9]))
        .json(json!({ "client_name": "cli" }))
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
    app.post(DEVICE)
        .with_ip(IpAddr::from([203, 0, 113, 10]))
        .json(json!({ "client_name": "cli" }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_cleanup_deletes_the_expired_rows(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let old = start(&app, json!(["issues:read"])).await;
    let spent = start(&app, json!(["issues:read"])).await;
    approve(&app, &user, &spent.user_code, "90d").await;
    let (status, _) = poll(&app, &spent.device_code).await;
    assert_eq!(status, 200);

    app.travel(601.seconds());
    let fresh = start(&app, json!(["issues:read"])).await;

    assert_eq!(device_authorizations::prune().await?, 2);

    assert_eq!(authorizations().await?.len(), 1);
    assert_poll_error(&app, &fresh.device_code, "authorization_pending").await;
    assert_poll_error(&app, &old.device_code, "invalid_grant").await;

    // The token of a spent code stays.
    assert_eq!(tokens_of(&user).await?.len(), 1);

    Ok(())
}

/// The default test app writes the mail to the log, and then the page makes no reset link.
fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

#[laravel::test(app = mail_app)]
async fn a_password_reset_denies_the_approved_logins_of_the_user(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "taylor@example.com" }).await?;
    let other = User::factory().create().await?;
    let approved = start(&app, json!(["issues:read"])).await;
    let of_other = start(&app, json!(["issues:read"])).await;
    let pending = start(&app, json!(["issues:read"])).await;
    approve(&app, &user, &approved.user_code, "90d").await;
    approve(&app, &other, &of_other.user_code, "90d").await;

    let mail = mail::fake();
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "taylor@example.com")])
        .await
        .assert_redirect_to("/forgot-password");
    let queued = mail.queued::<ResetPasswordEmail>();
    let token = queued.last().expect("a reset mail").mailable().token.clone();
    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "taylor@example.com"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_redirect_to("/login");

    // The approved login of the user gets no token after the reset.
    assert_poll_error(&app, &approved.device_code, "access_denied").await;
    assert!(tokens_of(&user).await?.is_empty());

    // The login of another user and a login that nobody approved do not change.
    let (status, body) = poll(&app, &of_other.device_code).await;
    assert_eq!(status, 200, "{body}");
    assert_poll_error(&app, &pending.device_code, "authorization_pending").await;

    Ok(())
}
