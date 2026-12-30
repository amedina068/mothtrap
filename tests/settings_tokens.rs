//! The token page of the dashboard: `GET /settings/tokens`, `POST /settings/tokens` and
//! `DELETE /settings/tokens/{id}`. A user sees and revokes only the API tokens of the user. The
//! value of a new token shows one time, in the `api_token` flash.

use app::models::{PersonalAccessToken, User};
use app::services::api_tokens::{self, INSTANCE_ADMIN};
use app::services::password_confirmation::CONFIRMED_AT;
use laravel::model::create;
use laravel::testing::prelude::*;

const PAGE: &str = "/settings/tokens";

fn confirmed() -> serde_json::Value {
    json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() })
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

async fn token_of(user: &User, name: &str, abilities: &[&str]) -> laravel::Result<api_tokens::NewToken> {
    Ok(api_tokens::create_token(user, name, &list(abilities), None)
        .await?
        .expect("the token request is valid"))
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

#[laravel::test]
async fn a_guest_goes_to_the_login_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token_of(&user, "laptop", &["issues:read"]).await?;

    app.get(PAGE).await.assert_redirect_to("/login");
    app.post(PAGE)
        .form([("name", "laptop"), ("abilities[]", "issues:read")])
        .await
        .assert_redirect_to("/login");
    app.delete(format!("{PAGE}/{}", token.token.id))
        .await
        .assert_redirect_to("/login");

    assert_eq!(tokens_of(&user).await?.len(), 1, "a guest changes nothing");

    Ok(())
}

#[laravel::test]
async fn the_page_and_the_create_need_a_recent_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let guarded = app.get(PAGE).acting_as(&user).await;
    guarded.assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Ftokens");

    // The Inertia client asks for HTML, so it goes to the confirmation page and back.
    app.post(PAGE)
        .acting_as(&user)
        .from(PAGE)
        .json(json!({ "name": "laptop", "abilities": ["issues:read"] }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Ftokens&interrupted=1");

    // An old confirmation does not count. A JSON client gets 423.
    let expired = laravel::now().timestamp().as_second() - 10_801;
    app.post(PAGE)
        .acting_as(&user)
        .with_session(json!({ CONFIRMED_AT: expired }))
        .json(json!({ "name": "laptop", "abilities": ["issues:read"] }))
        .await
        .assert_status(StatusCode::LOCKED);

    assert!(tokens_of(&user).await?.is_empty(), "no token without the password");

    Ok(())
}

#[laravel::test]
async fn a_new_token_shows_its_value_one_time_in_the_flash(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let created = app
        .post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .header("x-inertia", "true")
        .json(json!({ "name": "laptop", "abilities": ["issues:read", "releases:write"], "expiry": "30d" }))
        .await;
    created.assert_redirect_to(PAGE);

    let tokens = tokens_of(&user).await?;
    assert_eq!(tokens.len(), 1);
    let token = &tokens[0];
    assert_eq!(token.name, "laptop");
    assert_eq!(
        api_tokens::parse_abilities(token.abilities.as_deref()),
        Some(list(&["issues:read", "releases:read", "releases:write"])),
        "a write ability adds its read ability"
    );
    let expires_at = token.expires_at.expect("the token expires");
    let expected = laravel::now().timestamp().checked_add((30 * 24).hours())?;
    assert!((expires_at.as_second() - expected.as_second()).abs() < 60);

    let page = app.get(PAGE).acting_as(&user).with_cookies_from(&created).await;
    let inertia = page.assert_inertia();
    inertia
        .component("settings/Tokens")
        .flash("api_token.id", token.id)
        .flash("api_token.name", "laptop");
    let value = inertia.page().flash["api_token"]["value"]
        .as_str()
        .expect("the flash has the value")
        .to_owned();
    assert!(value.starts_with(&format!("{}|", token.id)));
    let found = api_tokens::authenticate(&value).await?.expect("the value works");
    assert_eq!(found.user.id, user.id);

    // The next page has no flash, and no copy of the value or the hash.
    let next = app.get(PAGE).acting_as(&user).with_cookies_from(&page).await;
    next.assert_inertia()
        .missing_flash("api_token")
        .has_count("tokens", 1)
        .missing("tokens.0.value")
        .missing("tokens.0.token");
    assert!(!next.text().contains(&value));
    assert!(!next.text().contains(&token.token));

    Ok(())
}

#[laravel::test]
async fn the_default_expiry_is_90_days_and_never_is_a_choice(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .header("x-inertia", "true")
        .json(json!({ "name": "ci", "abilities": ["releases:write"] }))
        .await
        .assert_redirect_to(PAGE);
    app.post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .header("x-inertia", "true")
        .json(json!({ "name": "forever", "abilities": ["issues:read"], "expiry": "never" }))
        .await
        .assert_redirect_to(PAGE);

    let tokens = tokens_of(&user).await?;
    let ci = tokens
        .iter()
        .find(|token| token.name == "ci")
        .expect("the ci token exists");
    let expected = laravel::now().timestamp().checked_add((90 * 24).hours())?;
    assert!((ci.expires_at.expect("the token expires").as_second() - expected.as_second()).abs() < 60);
    let forever = tokens
        .iter()
        .find(|token| token.name == "forever")
        .expect("the forever token exists");
    assert_eq!(forever.expires_at, None);

    Ok(())
}

#[laravel::test]
async fn the_list_shows_only_the_tokens_of_the_user_with_no_value(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let older = token_of(&user, "laptop", &["issues:read"]).await?;
    let newer = token_of(&user, "ci", &["releases:write"]).await?;
    token_of(&other, "not mine", &["issues:read"]).await?;

    let response = app.get(PAGE).acting_as(&user).with_session(confirmed()).await;
    response
        .assert_ok()
        .assert_inertia()
        .component("settings/Tokens")
        .has_count("tokens", 2)
        .equals("tokens.0.id", newer.token.id)
        .equals("tokens.0.name", "ci")
        .equals("tokens.0.abilities", json!(["releases:read", "releases:write"]))
        .has("tokens.0.created_at")
        .equals("tokens.0.last_used_at", json!(null))
        .equals("tokens.0.expires_at", json!(null))
        .equals("tokens.0.expired", false)
        .equals("tokens.1.id", older.token.id)
        .missing("tokens.0.value")
        .missing("tokens.0.token")
        .missing("tokens.0.user")
        .equals("abilities", json!(api_tokens::PRODUCT))
        .equals("expiries", json!(["7d", "30d", "90d", "180d", "365d", "never"]))
        .equals("defaultExpiry", "90d")
        .equals("mothtrapUrl", "http://localhost")
        .missing_flash("api_token");

    let text = response.text();
    for token in [&older, &newer] {
        assert!(!text.contains(&token.plain_text));
        assert!(!text.contains(&token.token.token));
    }
    assert!(!text.contains("not mine"));

    Ok(())
}

#[laravel::test]
async fn an_expired_token_is_marked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let yesterday = laravel::now().timestamp().checked_sub(24.hours())?;
    create!(PersonalAccessToken {
        tokenable_type: api_tokens::USER_TYPE,
        tokenable_id: user.id.get(),
        name: "old",
        token: api_tokens::hash("secret"),
        abilities: Some("[\"issues:read\"]".to_owned()),
        expires_at: Some(yesterday),
    })
    .await?;

    app.get(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .equals("tokens.0.name", "old")
        .equals("tokens.0.expired", true);

    Ok(())
}

#[laravel::test]
async fn the_page_refuses_an_instance_admin_token(app: Application) -> laravel::Result<()> {
    let owner = create!(User::factory() { is_owner: true }).await?;

    for abilities in [json!([INSTANCE_ADMIN]), json!([INSTANCE_ADMIN, "issues:read"])] {
        app.post(PAGE)
            .acting_as(&owner)
            .with_session(confirmed())
            .from(PAGE)
            .header("x-inertia", "true")
            .json(json!({ "name": "admin", "abilities": abilities, "expiry": "7d" }))
            .await
            .assert_invalid(&["abilities"])
            .assert_invalid_messages(&[("abilities", "instance_admin")]);
    }

    assert!(tokens_of(&owner).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn the_create_validates_the_name_the_abilities_and_the_expiry(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let post = |body: serde_json::Value| {
        app.post(PAGE)
            .acting_as(&user)
            .with_session(confirmed())
            .from(PAGE)
            .header("x-inertia", "true")
            .json(body)
    };

    post(json!({ "name": "", "abilities": [], "expiry": "2d" }))
        .await
        .assert_invalid(&["name", "abilities", "expiry"]);
    post(json!({ "abilities": ["issues:read"] }))
        .await
        .assert_invalid(&["name"])
        .assert_valid(&["abilities", "expiry"]);
    post(json!({ "name": "x".repeat(256), "abilities": ["issues:read"] }))
        .await
        .assert_invalid(&["name"]);
    post(json!({ "name": "laptop", "abilities": ["issues:remove"] }))
        .await
        .assert_invalid(&["abilities"])
        .assert_valid(&["name"]);
    post(json!({ "name": "laptop", "abilities": ["*"] }))
        .await
        .assert_invalid(&["abilities"]);

    // The Inertia client goes back to the page with the errors.
    post(json!({ "name": "", "abilities": ["issues:read"] }))
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect_to(PAGE)
        .assert_invalid(&["name"]);

    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_user_revokes_a_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token_of(&user, "laptop", &["issues:read"]).await?;
    let kept = token_of(&user, "ci", &["releases:write"]).await?;

    app.delete(format!("{PAGE}/{}", token.token.id))
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("settings/Tokens")
        .flash("toast", json!({ "type": "success", "message": "Token revoked." }))
        .has_count("tokens", 1)
        .equals("tokens.0.id", kept.token.id);

    assert!(PersonalAccessToken::find(token.token.id).await?.is_none());
    assert!(api_tokens::authenticate(&token.plain_text).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_token_of_another_user_is_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let token = token_of(&other, "theirs", &["issues:read"]).await?;

    app.delete(format!("{PAGE}/{}", token.token.id))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_not_found();
    app.delete(format!("{PAGE}/{}", token.token.id + 1000))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_not_found();
    app.delete(format!("{PAGE}/abc"))
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_not_found();

    assert!(PersonalAccessToken::find(token.token.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn a_token_can_have_each_product_ability(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .header("x-inertia", "true")
        .json(json!({ "name": "all", "abilities": api_tokens::PRODUCT }))
        .await
        .assert_redirect_to(PAGE);

    assert_eq!(tokens_of(&user).await?.len(), 1);

    Ok(())
}
