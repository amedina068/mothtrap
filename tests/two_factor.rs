//! Two-factor authentication: the setup routes of the security page, the challenge, the
//! recovery codes and the replay block. Ports `tests/Feature/Auth/TwoFactorChallengeTest.php` and
//! adds tests for the rules T1 to T8, D1 and D1b (B-064) of the plan.

use app::actions::two_factor as actions;
use app::models::User;
use app::services::two_factor;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXP";

fn confirmed() -> serde_json::Value {
    json!({ "auth.password_confirmed_at": laravel::now().timestamp().as_second() })
}

fn current_code() -> String {
    two_factor::code_at(SECRET, two_factor::current_step()).expect("a valid secret")
}

async fn user_with_two_factor(codes: &[&str]) -> laravel::Result<User> {
    let codes: Vec<String> = codes.iter().map(|code| (*code).to_owned()).collect();

    create!(User::factory() {
        email: "taylor@example.com",
        two_factor_secret: two_factor::encrypt(SECRET)?,
        two_factor_recovery_codes: two_factor::encrypt_recovery_codes(&codes)?,
        two_factor_confirmed_at: laravel::now(),
    })
    .await
}

/// Logs in with the password, so the session waits for the challenge. Returns the response with
/// the session cookie.
async fn start_challenge(app: &Application) -> TestResponse {
    let response = app
        .post("/login")
        .form([("email", "taylor@example.com"), ("password", "password")])
        .await;
    response.assert_redirect_to("/two-factor-challenge").assert_guest();

    response
}

// The challenge.

#[laravel::test]
async fn the_challenge_sends_a_guest_without_a_challenge_to_the_login(app: Application) -> laravel::Result<()> {
    app.get("/two-factor-challenge").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn the_challenge_page_renders(app: Application) -> laravel::Result<()> {
    user_with_two_factor(&[]).await?;
    let login = start_challenge(&app).await;

    app.get("/two-factor-challenge")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/TwoFactorChallenge");

    Ok(())
}

#[laravel::test]
async fn the_right_code_logs_in_with_a_new_session(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&[]).await?;
    let login = start_challenge(&app).await;

    let response = app
        .post("/two-factor-challenge")
        .with_cookies_from(&login)
        .form([("code", current_code().as_str())])
        .await;

    response
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user)
        .assert_session_missing("login.id")
        .assert_session_missing("login.remember");
    let cookie = laravel::config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone();
    let (before, after) = (login.cookie(&cookie), response.cookie(&cookie));
    assert!(before.is_some() && after.is_some());
    assert_ne!(before, after);

    Ok(())
}

#[laravel::test]
async fn a_code_works_one_time(app: Application) -> laravel::Result<()> {
    user_with_two_factor(&[]).await?;
    app.freeze_time();
    let code = current_code();

    let first = start_challenge(&app).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&first)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/dashboard");

    let second = start_challenge(&app).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&second)
        .from("/two-factor-challenge")
        .form([("code", code.as_str())])
        .await
        .assert_invalid_messages(&[("code", "The provided two factor authentication code was invalid.")])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn an_older_step_fails_after_a_newer_step_passed(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&[]).await?;
    app.freeze_time();
    let now = two_factor::current_step();
    let newer = two_factor::code_at(SECRET, now + 1).unwrap();
    let older = two_factor::code_at(SECRET, now).unwrap();

    assert!(actions::verify_code(&user, &newer).await?);
    assert!(!actions::verify_code(&user, &older).await?);
    assert!(!actions::verify_code(&user, &newer).await?);

    Ok(())
}

#[laravel::test]
async fn the_window_is_one_step_each_way(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&[]).await?;
    app.freeze_time();
    let now = two_factor::current_step();
    let far = two_factor::code_at(SECRET, now - 2).unwrap();
    let near: Vec<String> = (-1..=1)
        .map(|offset| two_factor::code_at(SECRET, now + offset).unwrap())
        .collect();

    if !near.contains(&far) {
        assert!(!actions::verify_code(&user, &far).await?);
    }
    assert!(actions::verify_code(&user, &near[0]).await?);

    Ok(())
}

#[laravel::test]
async fn a_wrong_code_logs_in_nobody(app: Application) -> laravel::Result<()> {
    user_with_two_factor(&[]).await?;
    let login = start_challenge(&app).await;

    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .from("/two-factor-challenge")
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"])
        .assert_session_missing_input("code")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_challenge_is_throttled(app: Application) -> laravel::Result<()> {
    user_with_two_factor(&[]).await?;
    let login = start_challenge(&app).await;

    for _ in 0..5 {
        app.post("/two-factor-challenge")
            .with_cookies_from(&login)
            .from("/two-factor-challenge")
            .form([("code", "000000")])
            .await
            .assert_invalid(&["code"]);
    }

    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .form([("code", current_code().as_str())])
        .await
        .assert_status(429)
        .assert_guest();

    // A new login does not reset the count: the key is the user.
    let again = start_challenge(&app).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&again)
        .form([("code", current_code().as_str())])
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn the_recovery_code_challenge_is_throttled(app: Application) -> laravel::Result<()> {
    user_with_two_factor(&["recovery-code-1"]).await?;
    let login = start_challenge(&app).await;

    for _ in 0..5 {
        app.post("/two-factor-challenge")
            .with_cookies_from(&login)
            .from("/two-factor-challenge")
            .form([("recovery_code", "wrong-code")])
            .await
            .assert_invalid_messages(&[("recovery_code", "The provided two factor recovery code was invalid.")])
            .assert_session_missing_input("recovery_code");
    }

    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .form([("recovery_code", "recovery-code-1")])
        .await
        .assert_status(429)
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_recovery_code_works_one_time_and_is_replaced(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["aaaaaaaaaa-aaaaaaaaaa", "bbbbbbbbbb-bbbbbbbbbb"]).await?;
    let login = start_challenge(&app).await;

    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .form([("recovery_code", "aaaaaaaaaa-aaaaaaaaaa")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    let codes = actions::recovery_codes(&User::find_or_fail(user.id).await?)?;
    assert_eq!(codes.len(), 2);
    assert!(!codes.contains(&"aaaaaaaaaa-aaaaaaaaaa".to_owned()));
    assert!(codes.contains(&"bbbbbbbbbb-bbbbbbbbbb".to_owned()));

    let again = start_challenge(&app).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&again)
        .from("/two-factor-challenge")
        .form([("recovery_code", "aaaaaaaaaa-aaaaaaaaaa")])
        .await
        .assert_invalid(&["recovery_code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn parallel_uses_of_one_code_pass_one_time(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&[]).await?;
    app.freeze_time();
    let code = current_code();

    let (first, second) = tokio::join!(actions::verify_code(&user, &code), actions::verify_code(&user, &code));
    let passes = [first?, second?].iter().filter(|passed| **passed).count();

    assert_eq!(passes, 1);
    assert!(!actions::verify_code(&user, &code).await?);

    Ok(())
}

#[laravel::test]
async fn many_wrong_codes_in_an_hour_need_a_recovery_code(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["dddddddddd-dddddddddd"]).await?;

    // Four wrong codes each minute stay under the limit of five a minute. The hour limit refills
    // one try each 3 minutes, so 28 wrong codes in 7 minutes are over it.
    for _ in 0..7 {
        let login = start_challenge(&app).await;
        for _ in 0..4 {
            app.post("/two-factor-challenge")
                .with_cookies_from(&login)
                .from("/two-factor-challenge")
                .form([("code", "000000")])
                .await
                .assert_invalid(&["code"]);
        }
        app.travel(61.seconds());
    }

    // The right code no longer works this hour.
    let login = start_challenge(&app).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .from("/two-factor-challenge")
        .form([("code", current_code().as_str())])
        .await
        .assert_invalid_messages(&[("code", "Too many wrong codes. Use a recovery code")])
        .assert_guest();

    // A recovery code still works.
    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .form([("recovery_code", "dddddddddd-dddddddddd")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn parallel_spends_of_one_recovery_code_pass_one_time(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["cccccccccc-cccccccccc"]).await?;

    let (first, second) = tokio::join!(
        actions::use_recovery_code(user.id, "cccccccccc-cccccccccc"),
        actions::use_recovery_code(user.id, "cccccccccc-cccccccccc"),
    );
    let passes = [first?, second?].iter().filter(|passed| **passed).count();

    assert_eq!(passes, 1);
    let _ = app;

    Ok(())
}

#[laravel::test]
async fn a_secret_that_does_not_decrypt_fails_closed(app: Application) -> laravel::Result<()> {
    create!(User::factory() {
        email: "taylor@example.com",
        two_factor_secret: "not-encrypted",
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;
    let login = start_challenge(&app).await;

    app.post("/two-factor-challenge")
        .with_cookies_from(&login)
        .from("/two-factor-challenge")
        .form([("code", current_code().as_str())])
        .await
        .assert_invalid(&["code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_user_with_an_unconfirmed_setup_logs_in_with_the_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() {
        email: "taylor@example.com",
        two_factor_secret: two_factor::encrypt(SECRET)?,
    })
    .await?;

    app.post("/login")
        .form([("email", "taylor@example.com"), ("password", "password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

// The setup routes.

#[laravel::test]
async fn each_setup_route_needs_a_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password?interrupted=1");
    for path in [
        "/user/two-factor-qr-code",
        "/user/two-factor-secret-key",
        "/user/two-factor-recovery-codes",
    ] {
        app.get(path)
            .acting_as(&user)
            .header("accept", "application/json")
            .await
            .assert_status(423);
    }
    app.post("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password?interrupted=1");
    app.delete("/user/two-factor-authentication")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password?interrupted=1");

    Ok(())
}

#[laravel::test]
async fn the_setup_makes_an_encrypted_secret_and_eight_codes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-enabled");

    let user = User::find_or_fail(user.id).await?;
    let stored = user.two_factor_secret.clone().expect("a secret");
    let secret = actions::secret(&user)?.expect("a secret");
    // 160 bits as base32.
    assert_eq!(secret.len(), 32);
    assert!(!stored.contains(&secret));
    assert_eq!(actions::recovery_codes(&user)?.len(), 8);
    assert!(user.two_factor_confirmed_at.is_none());
    assert!(!user.has_enabled_two_factor_authentication());

    Ok(())
}

#[laravel::test]
async fn the_pending_setup_shows_the_qr_code_the_key_and_the_codes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let user = User::find_or_fail(user.id).await?;
    let secret = actions::secret(&user)?.unwrap();

    let qr = app
        .get("/user/two-factor-qr-code")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    qr.assert_ok().assert_json_path(
        "url",
        format!(
            "otpauth://totp/{}:{}?secret={secret}&issuer={}&algorithm=SHA1&digits=6&period=30",
            laravel::config().app.name.replace(' ', "%20"),
            user.email.replace('@', "%40"),
            laravel::config().app.name.replace(' ', "%20"),
        ),
    );
    let svg = qr.json()["svg"].as_str().unwrap().to_owned();
    assert!(svg.starts_with("<svg") && !svg.contains("<text") && !svg.contains(&user.email));

    app.get("/user/two-factor-secret-key")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_json(json!({ "secretKey": secret }));
    app.get("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_ok()
        .assert_json_count(8);

    Ok(())
}

#[laravel::test]
async fn the_confirm_turns_it_on_and_flashes_the_codes_one_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let user = User::find_or_fail(user.id).await?;
    let secret = actions::secret(&user)?.unwrap();
    let codes = actions::recovery_codes(&user)?;
    let code = two_factor::code_at(&secret, two_factor::current_step()).unwrap();

    let response = app
        .post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .form([("code", code.as_str())])
        .await;
    response
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-confirmed");

    // `acting_as` keeps the user of the test, so the next request gets the stored user.
    let user = User::find_or_fail(user.id).await?;
    app.get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&response)
        .await
        .assert_ok()
        .assert_inertia()
        .component("settings/Security")
        .equals("twoFactorEnabled", true)
        .flash("recovery_codes", &codes);

    let user = User::find_or_fail(user.id).await?;
    assert!(user.has_enabled_two_factor_authentication());

    Ok(())
}

#[laravel::test]
async fn a_wrong_confirm_code_is_an_error_in_the_setup_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let user = User::find_or_fail(user.id).await?;

    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .form([("code", "000000")])
        .await
        .assert_invalid_in("confirmTwoFactorAuthentication", &["code"]);

    assert!(User::find_or_fail(user.id).await?.two_factor_confirmed_at.is_none());

    Ok(())
}

#[laravel::test]
async fn the_confirm_without_a_pending_setup_is_an_error(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .form([("code", "123456")])
        .await
        .assert_invalid_in("confirmTwoFactorAuthentication", &["code"]);

    Ok(())
}

#[laravel::test]
async fn after_the_confirm_the_secret_routes_answer_404(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["aaaaaaaaaa-aaaaaaaaaa"]).await?;

    for path in [
        "/user/two-factor-qr-code",
        "/user/two-factor-secret-key",
        "/user/two-factor-recovery-codes",
    ] {
        app.get(path)
            .acting_as(&user)
            .with_session(confirmed())
            .header("accept", "application/json")
            .await
            .assert_status(404);
    }

    Ok(())
}

#[laravel::test]
async fn enable_changes_nothing_after_the_confirm(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&[]).await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_redirect();

    let fresh = User::find_or_fail(user.id).await?;
    assert_eq!(fresh.two_factor_secret, user.two_factor_secret);
    assert!(fresh.has_enabled_two_factor_authentication());

    Ok(())
}

#[laravel::test]
async fn a_second_enable_replaces_a_pending_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let first = actions::secret(&User::find_or_fail(user.id).await?)?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let second = actions::secret(&User::find_or_fail(user.id).await?)?;

    assert!(first.is_some() && second.is_some());
    assert_ne!(first, second);

    Ok(())
}

#[laravel::test]
async fn the_regenerate_flashes_new_codes_and_the_old_codes_stop(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["aaaaaaaaaa-aaaaaaaaaa"]).await?;

    let response = app
        .post("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .follow_redirects()
        .await;

    let codes = actions::recovery_codes(&User::find_or_fail(user.id).await?)?;
    assert_eq!(codes.len(), 8);
    assert!(!codes.contains(&"aaaaaaaaaa-aaaaaaaaaa".to_owned()));
    response
        .assert_ok()
        .assert_inertia()
        .component("settings/Security")
        .flash("recovery_codes", &codes);

    Ok(())
}

#[laravel::test]
async fn the_disable_removes_the_secret_and_the_codes(app: Application) -> laravel::Result<()> {
    let user = user_with_two_factor(&["aaaaaaaaaa-aaaaaaaaaa"]).await?;

    app.delete("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-disabled");

    let user = User::find_or_fail(user.id).await?;
    assert!(user.two_factor_secret.is_none());
    assert!(user.two_factor_recovery_codes.is_none());
    assert!(user.two_factor_confirmed_at.is_none());

    Ok(())
}

// Two requests at the same time. `acting_as` keeps the user that the test loaded, so the handler sees
// the row from before the other request.

const OTHER_SECRET: &str = "GEZDGNBVGY3TQOJQ";

async fn user_with_a_pending_setup() -> laravel::Result<User> {
    create!(User::factory() {
        email: "taylor@example.com",
        two_factor_secret: two_factor::encrypt(SECRET)?,
        two_factor_recovery_codes: two_factor::encrypt_recovery_codes(&["aaaaaaaaaa-aaaaaaaaaa".to_owned()])?,
    })
    .await
}

async fn confirm_in_another_window(user: &User) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .two_factor_confirmed_at(Some(laravel::now()))
        .await?;

    Ok(())
}

async fn set_the_secret_in_another_window(user: &User, secret: Option<&str>) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .two_factor_secret(secret.map(two_factor::encrypt).transpose()?)
        .await?;

    Ok(())
}

/// The session of a page load one minute after the setup started. That page load ends the setup.
fn later_page_load() -> serde_json::Value {
    let now = laravel::now().timestamp().as_second();

    json!({
        "auth.password_confirmed_at": now,
        "two_factor_empty_at": now - 60,
        "two_factor_confirming_at": now - 60,
    })
}

async fn send_the_code(app: &Application, user: &User) -> TestResponse {
    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(user)
        .with_session(confirmed())
        .from("/settings/security")
        .form([("code", current_code().as_str())])
        .await
}

fn code_error(response: &TestResponse) -> String {
    let errors = response.session("errors").expect("the session has errors");

    errors["confirmTwoFactorAuthentication"]["code"].to_string()
}

#[laravel::test]
async fn enable_keeps_a_setup_that_another_window_confirmed(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    confirm_in_another_window(&user).await?;

    let response = app
        .post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .from("/settings/security")
        .await;
    response.assert_redirect_to("/settings/security");

    let fresh = User::find_or_fail(user.id).await?;
    assert_eq!(fresh.two_factor_secret, user.two_factor_secret);
    assert_eq!(fresh.two_factor_recovery_codes, user.two_factor_recovery_codes);
    assert!(fresh.has_enabled_two_factor_authentication());

    Ok(())
}

/// Before, a page load during the confirm could leave a confirmation with no secret.
#[laravel::test]
async fn enable_repairs_a_confirmation_with_no_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    confirm_in_another_window(&user).await?;
    let user = User::find_or_fail(user.id).await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_redirect();

    let fresh = User::find_or_fail(user.id).await?;
    assert!(fresh.two_factor_secret.is_some());
    assert!(fresh.two_factor_confirmed_at.is_none());

    Ok(())
}

#[laravel::test]
async fn the_code_of_an_old_secret_confirms_no_new_secret(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    set_the_secret_in_another_window(&user, Some(OTHER_SECRET)).await?;

    let response = send_the_code(&app, &user).await;

    response.assert_invalid_in("confirmTwoFactorAuthentication", &["code"]);
    assert!(
        code_error(&response).contains(actions::SETUP_CHANGED),
        "{}",
        code_error(&response)
    );
    let fresh = User::find_or_fail(user.id).await?;
    assert!(fresh.two_factor_confirmed_at.is_none());
    assert_eq!(actions::secret(&fresh)?.as_deref(), Some(OTHER_SECRET));

    Ok(())
}

#[laravel::test]
async fn a_code_confirms_no_setup_that_another_window_ended(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    set_the_secret_in_another_window(&user, None).await?;

    let response = send_the_code(&app, &user).await;

    assert!(
        code_error(&response).contains(actions::SETUP_CHANGED),
        "{}",
        code_error(&response)
    );
    assert!(User::find_or_fail(user.id).await?.two_factor_confirmed_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_second_confirm_says_that_it_is_already_on(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    confirm_in_another_window(&user).await?;
    let on = User::find_or_fail(user.id).await?;

    for loaded in [&user, &on] {
        let response = send_the_code(&app, loaded).await;
        assert!(
            code_error(&response).contains(actions::ALREADY_ON),
            "{}",
            code_error(&response)
        );
    }
    assert_eq!(
        User::find_or_fail(user.id).await?.two_factor_confirmed_at,
        on.two_factor_confirmed_at
    );

    Ok(())
}

#[laravel::test]
async fn disable_removes_what_another_window_wrote(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    set_the_secret_in_another_window(&user, Some(SECRET)).await?;
    confirm_in_another_window(&user).await?;

    app.delete("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_redirect();

    let fresh = User::find_or_fail(user.id).await?;
    assert!(fresh.two_factor_secret.is_none());
    assert!(fresh.two_factor_confirmed_at.is_none());

    Ok(())
}

#[laravel::test]
async fn the_security_page_keeps_a_setup_that_another_window_confirmed(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    confirm_in_another_window(&user).await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(later_page_load())
        .await
        .assert_ok()
        .assert_inertia()
        .equals("twoFactorEnabled", true);

    let fresh = User::find_or_fail(user.id).await?;
    assert_eq!(fresh.two_factor_secret, user.two_factor_secret);
    assert_eq!(fresh.two_factor_recovery_codes, user.two_factor_recovery_codes);
    assert!(fresh.has_enabled_two_factor_authentication());

    Ok(())
}

#[laravel::test]
async fn the_security_page_ends_only_the_setup_that_it_loaded(app: Application) -> laravel::Result<()> {
    let user = user_with_a_pending_setup().await?;
    set_the_secret_in_another_window(&user, Some(OTHER_SECRET)).await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(later_page_load())
        .await
        .assert_ok();
    let fresh = User::find_or_fail(user.id).await?;
    assert_eq!(actions::secret(&fresh)?.as_deref(), Some(OTHER_SECRET));

    // The page that loads the new setup ends it.
    app.get("/settings/security")
        .acting_as(&fresh)
        .with_session(later_page_load())
        .await
        .assert_ok();
    let ended = User::find_or_fail(user.id).await?;
    assert!(ended.two_factor_secret.is_none() && ended.two_factor_recovery_codes.is_none());

    Ok(())
}

/// A JSON client gets `200` with an empty JSON string, as the Fortify responses
/// (`TwoFactorEnabledResponse`, `TwoFactorConfirmedResponse`, `TwoFactorDisabledResponse` and
/// `RecoveryCodesGeneratedResponse`) answer a request that wants JSON.
#[laravel::test]
async fn a_json_client_gets_200_from_each_setup_write(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed())
        .header("accept", "application/json")
        .await
        .assert_ok();

    let pending = User::find_or_fail(user.id).await?;
    let secret = actions::secret(&pending)?.expect("a pending secret");
    let code = two_factor::code_at(&secret, two_factor::current_step()).expect("a valid secret");

    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&pending)
        .with_session(confirmed())
        .header("accept", "application/json")
        .json(json!({ "code": code }))
        .await
        .assert_ok();

    let confirmed_user = User::find_or_fail(user.id).await?;
    assert!(confirmed_user.has_enabled_two_factor_authentication());

    app.post("/user/two-factor-recovery-codes")
        .acting_as(&confirmed_user)
        .with_session(confirmed())
        .header("accept", "application/json")
        .await
        .assert_ok();

    app.delete("/user/two-factor-authentication")
        .acting_as(&confirmed_user)
        .with_session(confirmed())
        .header("accept", "application/json")
        .await
        .assert_ok();

    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_none());

    Ok(())
}
