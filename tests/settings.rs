//! The account pages. Ports `tests/Feature/Settings/ProfileUpdateTest.php` and
//! `tests/Feature/Settings/SecurityTest.php` (the passkey and the disabled-feature tests do not
//! apply: passkeys do not exist and two-factor authentication is always on).

use app::actions::two_factor as actions;
use app::http::handlers::settings::profile;
use app::mail::email_changed_mail::EmailChangedMail;
use app::models::User;
use app::services::two_factor;
use laravel::hash;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;

/// The start of the message over the limit of the password checks.
const TOO_MANY_PASSWORDS: &str = "Too many password attempts. Please try again in";

fn confirmed() -> serde_json::Value {
    json!({ "auth.password_confirmed_at": laravel::now().timestamp().as_second() })
}

// The profile page.

#[laravel::test]
async fn the_profile_page_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/profile")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("settings/Profile")
        .equals("mustVerifyEmail", false);

    Ok(())
}

#[laravel::test]
async fn settings_goes_to_the_profile(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/profile");

    Ok(())
}

#[laravel::test]
async fn the_profile_page_says_if_the_email_needs_a_verification(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.get("/settings/profile")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mustVerifyEmail", true);

    Ok(())
}

#[laravel::test]
async fn the_profile_can_be_updated(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let mail = mail::fake();
    let old_email = user.email.clone();

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([
            ("name", "Test User"),
            ("email", "test@example.com"),
            ("password", "password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/settings/profile");

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.name, "Test User");
    assert_eq!(user.email, "test@example.com");
    assert!(user.email_verified_at.is_none());

    // The old address gets a notice with both addresses.
    mail.assert_queued_where::<EmailChangedMail>(|email| {
        email.has_to(&old_email)
            && email.mailable().new_email == "test@example.com"
            && email.mailable().text().contains(&old_email)
    });

    Ok(())
}

#[laravel::test]
async fn an_email_change_needs_the_current_password(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mail = mail::fake();

    for (password, message) in [
        (None, profile::PASSWORD_REQUIRED),
        (Some(""), profile::PASSWORD_REQUIRED),
        (Some("wrong-password"), "The password is incorrect."),
    ] {
        let mut fields = vec![("name", "Test User"), ("email", "new@example.com")];
        if let Some(password) = password {
            fields.push(("password", password));
        }
        app.patch("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .form(fields)
            .await
            .assert_invalid_messages(&[("password", message)]);
    }

    let unchanged = User::find_or_fail(user.id).await?;
    assert_eq!(unchanged.email, user.email);
    assert!(unchanged.email_verified_at.is_some());
    mail.assert_nothing_sent();

    // A change of the name alone needs no password and sends no notice.
    app.patch("/settings/profile")
        .acting_as(&user)
        .form([("name", "New Name"), ("email", user.email.as_str())])
        .await
        .assert_valid(&[]);
    assert_eq!(User::find_or_fail(user.id).await?.name, "New Name");
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn the_email_is_stored_in_lowercase_so_the_user_can_still_log_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([
            ("name", "Test User"),
            ("email", "Test@Example.com"),
            ("password", "password"),
        ])
        .await
        .assert_valid(&[]);

    assert_eq!(User::find_or_fail(user.id).await?.email, "test@example.com");

    app.post("/login")
        .form([("email", "Test@Example.com"), ("password", "password")])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn the_email_must_be_unique_regardless_of_case(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "taken@example.com" }).await?;
    let user = User::factory().create().await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form([("name", "Test User"), ("email", "Taken@Example.com")])
        .await
        .assert_invalid(&["email"])
        .assert_redirect_to("/settings/profile");

    Ok(())
}

#[laravel::test]
async fn the_verification_stays_when_the_email_does_not_change(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([("name", "Test User"), ("email", user.email.as_str())])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/settings/profile");

    assert!(User::find_or_fail(user.id).await?.email_verified_at.is_some());

    Ok(())
}

#[laravel::test]
async fn the_profile_needs_a_name_and_a_valid_email(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form([("name", ""), ("email", "not-an-email")])
        .await
        .assert_invalid(&["name", "email"]);

    Ok(())
}

// The security page.

#[laravel::test]
async fn the_security_page_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_ok()
        .assert_inertia()
        .component("settings/Security")
        .missing("canManagePasskeys")
        .missing("passkeys")
        .equals("canManageTwoFactor", true)
        .equals("twoFactorEnabled", false)
        .equals("requiresConfirmation", true)
        .has("passwordRules")
        .equals("passwordHint", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_security_page_needs_a_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/security")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Fsecurity");

    Ok(())
}

/// The page load right after the enable request keeps the new setup, so the dialog can read the QR
/// code. Fortify `ensureStateIsValid()` marks the time of this load.
#[laravel::test]
async fn the_security_page_keeps_a_setup_that_just_began(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { two_factor_secret: two_factor::encrypt("JBSWY3DPEHPK3PXP")? }).await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("twoFactorEnabled", false);

    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_some());

    Ok(())
}

/// A later page load ends a setup that the user did not confirm.
#[laravel::test]
async fn the_security_page_ends_a_pending_setup(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { two_factor_secret: two_factor::encrypt("JBSWY3DPEHPK3PXP")? }).await?;
    let mut session = confirmed();
    session["two_factor_empty_at"] = json!(laravel::now().timestamp().as_second() - 30);
    session["two_factor_confirming_at"] = json!(laravel::now().timestamp().as_second() - 30);

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(session)
        .await
        .assert_inertia()
        .equals("twoFactorEnabled", false);

    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_none());

    Ok(())
}

/// A wrong code redirects back with an error on the code. A later page load keeps the setup, so
/// the user can type the code again. The code is not old input.
#[laravel::test]
async fn the_security_page_keeps_a_setup_after_a_wrong_code(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = app
        .get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed())
        .await;
    let enabled = app
        .post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_cookies_from(&first)
        .from("/settings/security")
        .await;
    // `acting_as` keeps the user of the test, so each request gets the stored user.
    let user = User::find_or_fail(user.id).await?;
    let setup = app
        .get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&enabled)
        .await;
    let secret = actions::secret(&user)?.expect("a pending setup");

    let wrong = app
        .post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_cookies_from(&setup)
        .from("/settings/security")
        .form([("code", "000000")])
        .await;
    wrong
        .assert_invalid_in("confirmTwoFactorAuthentication", &["code"])
        .assert_session_missing_input("code");

    // A later second, so this load is not the load right after the enable.
    app.travel(2.seconds());
    let again = app
        .get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&wrong)
        .await;
    again.assert_ok();
    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_some());

    let code = two_factor::code_at(&secret, two_factor::current_step()).expect("a code");
    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_cookies_from(&again)
        .from("/settings/security")
        .form([("code", code.as_str())])
        .await
        .assert_session_has("status", "two-factor-authentication-confirmed");

    assert!(
        User::find_or_fail(user.id)
            .await?
            .has_enabled_two_factor_authentication()
    );

    Ok(())
}

#[laravel::test]
async fn the_security_page_keeps_a_confirmed_setup(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() {
        two_factor_secret: two_factor::encrypt("JBSWY3DPEHPK3PXP")?,
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("twoFactorEnabled", true);

    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_some());

    Ok(())
}

#[laravel::test]
async fn the_password_can_be_updated(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put("/settings/password")
        .acting_as(&user)
        .from("/settings/security")
        .form([
            ("current_password", "password"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/settings/security");

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);

    Ok(())
}

#[laravel::test]
async fn the_correct_password_must_be_provided_to_update_the_password(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put("/settings/password")
        .acting_as(&user)
        .from("/settings/security")
        .form([
            ("current_password", "wrong-password"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_invalid(&["current_password"])
        .assert_session_missing_input("current_password")
        .assert_session_missing_input("password")
        .assert_session_missing_input("password_confirmation")
        .assert_redirect_to("/settings/security");

    Ok(())
}

#[laravel::test]
async fn the_password_change_needs_a_verified_email(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.put("/settings/password")
        .acting_as(&user)
        .form([
            ("current_password", "password"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_redirect_to("/email/verify");

    Ok(())
}

#[laravel::test]
async fn the_password_change_is_throttled(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..6 {
        app.put("/settings/password")
            .acting_as(&user)
            .from("/settings/security")
            .form([("current_password", "wrong")])
            .await
            .assert_invalid(&["current_password"]);
    }

    app.put("/settings/password")
        .acting_as(&user)
        .from("/settings/security")
        .form([("current_password", "password")])
        .await
        .assert_invalid_messages(&[("current_password", TOO_MANY_PASSWORDS)])
        .assert_redirect_to("/settings/security");

    Ok(())
}

/// Six wrong passwords, from three addresses and on two pages, lock each password check of the user.
#[laravel::test]
async fn all_password_checks_of_a_user_share_one_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let change_email = |user: &User, address: [u8; 4], password: &'static str| {
        app.patch("/settings/profile")
            .acting_as(user)
            .with_ip(std::net::IpAddr::from(address))
            .from("/settings/profile")
            .form([
                ("name", "Test User"),
                ("email", "new@example.com"),
                ("password", password),
            ])
    };

    for address in [[203, 0, 113, 1], [203, 0, 113, 2], [203, 0, 113, 3]] {
        change_email(&user, address, "wrong")
            .await
            .assert_invalid_messages(&[("password", "The password is incorrect.")]);
        app.delete("/settings/profile")
            .acting_as(&user)
            .with_ip(std::net::IpAddr::from(address))
            .from("/settings/profile")
            .form([("password", "wrong")])
            .await
            .assert_invalid_messages(&[("password", "The password is incorrect.")]);
    }

    // The right password does not pass the lock, from no address and on no page.
    change_email(&user, [198, 51, 100, 9], "password")
        .await
        .assert_invalid_messages(&[("password", TOO_MANY_PASSWORDS)])
        .assert_redirect_to("/settings/profile");
    app.delete("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form([("password", "password")])
        .await
        .assert_invalid_messages(&[("password", TOO_MANY_PASSWORDS)])
        .assert_redirect_to("/settings/profile");
    app.put("/settings/password")
        .acting_as(&user)
        .from("/settings/security")
        .form([("current_password", "password")])
        .await
        .assert_invalid_messages(&[("current_password", TOO_MANY_PASSWORDS)]);
    app.post("/user/confirm-password")
        .acting_as(&user)
        .from("/user/confirm-password")
        .form([("password", "password")])
        .await
        .assert_invalid_messages(&[("password", TOO_MANY_PASSWORDS)]);
    assert_eq!(User::find_or_fail(user.id).await?.email, user.email);

    // A JSON client gets the status 429 with the same message.
    let answer = app
        .delete("/settings/profile")
        .acting_as(&user)
        .json(json!({ "password": "password" }))
        .await;
    answer.assert_status(429);
    let error = answer.json()["errors"]["password"][0]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(error.starts_with(TOO_MANY_PASSWORDS), "{error}");

    // The limit is for one user, and it ends after one minute.
    change_email(&other, [203, 0, 113, 1], "wrong")
        .await
        .assert_invalid_messages(&[("password", "The password is incorrect.")]);
    app.travel(61.seconds());
    change_email(&user, [203, 0, 113, 1], "password")
        .await
        .assert_valid(&[]);

    Ok(())
}

#[laravel::test]
async fn a_change_of_the_name_does_not_use_the_password_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for number in 0..10 {
        let name = format!("Name {number}");
        app.patch("/settings/profile")
            .acting_as(&user)
            .form([("name", name.as_str()), ("email", user.email.as_str())])
            .await
            .assert_valid(&[]);
    }

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([
            ("name", "New Name"),
            ("email", "new@example.com"),
            ("password", "password"),
        ])
        .await
        .assert_valid(&[]);
    assert_eq!(User::find_or_fail(user.id).await?.email, "new@example.com");

    Ok(())
}

// The appearance page.

#[laravel::test]
async fn the_appearance_page_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/appearance")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("settings/Appearance");

    Ok(())
}

#[laravel::test]
async fn the_settings_pages_need_a_login(app: Application) -> laravel::Result<()> {
    for path in ["/settings/profile", "/settings/security", "/settings/appearance"] {
        app.get(path).await.assert_redirect_to("/login");
    }

    Ok(())
}
