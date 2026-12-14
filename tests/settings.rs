//! The account pages. Ports `tests/Feature/Settings/ProfileUpdateTest.php` and
//! `tests/Feature/Settings/SecurityTest.php` (the passkey and the disabled-feature tests do not
//! apply: passkeys do not exist and two-factor authentication is always on).

use app::models::User;
use app::services::two_factor;
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;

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

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([("name", "Test User"), ("email", "test@example.com")])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/settings/profile");

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.name, "Test User");
    assert_eq!(user.email, "test@example.com");
    assert!(user.email_verified_at.is_none());

    Ok(())
}

#[laravel::test]
async fn the_email_is_stored_in_lowercase_so_the_user_can_still_log_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([("name", "Test User"), ("email", "Test@Example.com")])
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
        .has("passwordRules");

    Ok(())
}

#[laravel::test]
async fn the_security_page_needs_a_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/security")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password");

    Ok(())
}

#[laravel::test]
async fn the_security_page_ends_a_pending_setup(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { two_factor_secret: two_factor::encrypt("JBSWY3DPEHPK3PXP")? }).await?;

    app.get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("twoFactorEnabled", false);

    assert!(User::find_or_fail(user.id).await?.two_factor_secret.is_none());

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
        .form([("current_password", "wrong")])
        .await
        .assert_status(429);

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
