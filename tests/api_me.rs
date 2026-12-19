//! `GET /api/v1/me`: the user, the organizations, the token and the server version of an API
//! token. Each `/api/v1` answer has the `Mothtrap-Version` header.

mod support;

use app::ingest::http::batch::PROTOCOL_VERSION;
use app::models::{Organization, OrganizationUser, PersonalAccessToken, Role, User};
use app::services::api_tokens;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

fn token_id(token: &str) -> i64 {
    token.split('|').next().unwrap_or_default().parse().unwrap_or_default()
}

fn versioned_app() -> Application {
    app::testing::configure().with_env("APP_VERSION", "9.8.7").create()
}

#[laravel::test(app = versioned_app)]
async fn me_returns_the_user_the_organizations_the_token_and_the_server(app: Application) -> laravel::Result<()> {
    let (user, organization, _) = workspace(Role::Owner).await?;
    let second = create!(Organization {
        name: "Second",
        slug: "second",
    })
    .await?;
    create!(OrganizationUser {
        organization_id: second.id,
        user_id: user.id,
        role: Role::Member,
    })
    .await?;
    let expires = laravel::now().timestamp().checked_add((30 * 24).hours())?;
    let token = api_tokens::create_token(&user, "laptop", &["issues:write".to_owned()], Some(expires))
        .await?
        .expect("the token request is valid");

    let body = app
        .get("/api/v1/me")
        .token(&token.plain_text)
        .await
        .assert_ok()
        .assert_header("mothtrap-version", "9.8.7")
        .json();
    let used = PersonalAccessToken::find(token.token.id).await?.expect("the token row");

    assert_eq!(
        body,
        json!({
            "data": {
                "user": { "id": user.id, "name": user.name, "email": user.email },
                "organizations": [
                    { "id": organization.id, "name": "Acme", "slug": organization.slug, "role": "owner" },
                    { "id": second.id, "name": "Second", "slug": "second", "role": "member" },
                ],
                "token": {
                    "id": token.token.id,
                    "name": "laptop",
                    "abilities": ["issues:read", "issues:write"],
                    "expires_at": app::support::utc::iso_opt(used.expires_at),
                    "last_used_at": app::support::utc::iso_opt(used.last_used_at),
                },
                "server": { "version": "9.8.7", "protocol": PROTOCOL_VERSION },
            }
        })
    );
    assert!(
        body["data"]["token"]["last_used_at"].is_string(),
        "the guard writes last_used_at"
    );

    Ok(())
}

#[laravel::test]
async fn a_token_with_no_ability_list_shows_each_product_ability(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Member).await?;

    for (name, abilities) in [("null", None), ("empty", Some("[]")), ("star", Some("[\"*\"]"))] {
        let secret = format!("{name}-secret-from-php");
        let row = create!(PersonalAccessToken {
            tokenable_type: "App\\Models\\User",
            tokenable_id: user.id.get(),
            name: name,
            token: api_tokens::hash(&secret),
            abilities: abilities.map(str::to_owned),
        })
        .await?;

        app.get("/api/v1/me")
            .token(format!("{}|{secret}", row.id))
            .await
            .assert_ok()
            .assert_json_path("data.token.abilities", json!(api_tokens::PRODUCT))
            .assert_json_path("data.token.expires_at", Value::Null);
    }

    Ok(())
}

#[laravel::test]
async fn me_never_shows_the_secret_or_the_hash_of_the_token(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let token = token(&user, &["projects:read"]).await;
    let (_, secret) = token.split_once('|').expect("id|secret");

    let text = app.get("/api/v1/me").token(&token).await.assert_ok().text();

    assert!(!text.contains(secret), "{text}");
    assert!(!text.contains(&api_tokens::hash(secret)), "{text}");
    assert!(!text.contains("\"value\""), "{text}");

    Ok(())
}

#[laravel::test]
async fn me_with_no_token_gets_401_with_the_version_header(app: Application) -> laravel::Result<()> {
    app.get("/api/v1/me")
        .await
        .assert_status(401)
        .assert_header("mothtrap-version", &app::services::instance_status::version())
        .assert_exact_json(json!({ "message": "Unauthenticated." }));

    Ok(())
}

#[laravel::test]
async fn an_instance_admin_token_gets_403(app: Application) -> laravel::Result<()> {
    let owner = create!(User::factory() { is_owner: true }).await?;
    let admin = token(&owner, &[api_tokens::INSTANCE_ADMIN]).await;

    app.get("/api/v1/me")
        .token(&admin)
        .await
        .assert_status(403)
        .assert_header("mothtrap-version", &app::services::instance_status::version())
        .assert_exact_json(json!({ "message": "This token does not have a product ability." }));

    Ok(())
}

#[laravel::test]
async fn an_expired_or_revoked_token_gets_401(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;

    let expired = token(&user, &["projects:read"]).await;
    let past = app::support::utc::civil(laravel::now().timestamp().checked_sub(1.minute())?);
    db::table("personal_access_tokens")
        .filter(col("id").eq(token_id(&expired)))
        .update(values! { expires_at: past })
        .await?;
    app.get("/api/v1/me")
        .token(&expired)
        .await
        .assert_status(401)
        .assert_exact_json(json!({ "message": "Unauthenticated." }));

    let revoked = token(&user, &["projects:read"]).await;
    app.get("/api/v1/me").token(&revoked).await.assert_ok();
    assert!(api_tokens::revoke(token_id(&revoked)).await?);
    app.get("/api/v1/me")
        .token(&revoked)
        .await
        .assert_status(401)
        .assert_exact_json(json!({ "message": "Unauthenticated." }));

    Ok(())
}

#[laravel::test(app = versioned_app)]
async fn each_api_answer_has_the_version_header(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["projects:read"]).await;

    app.get("/api/v1/projects")
        .token(&token)
        .await
        .assert_ok()
        .assert_header("mothtrap-version", "9.8.7");
    app.get("/api/v1/projects")
        .await
        .assert_status(401)
        .assert_header("mothtrap-version", "9.8.7");
    app.get(format!("/api/v1/projects/{}/issues", project.id))
        .token(&token)
        .await
        .assert_status(403)
        .assert_header("mothtrap-version", "9.8.7");
    app.get("/api/v1/projects/999999999")
        .token(&token)
        .await
        .assert_status(404)
        .assert_header("mothtrap-version", "9.8.7");
    app.get("/api/v1/projects?cursor=bad")
        .token(&token)
        .await
        .assert_status(422)
        .assert_header("mothtrap-version", "9.8.7");

    // The web pages do not send it.
    app.get("/login").await.assert_header_missing("mothtrap-version");

    Ok(())
}

fn limited_app() -> Application {
    app::testing::configure()
        .with_envs([("APP_VERSION", "9.8.7"), ("MOTHTRAP_API_RATE_LIMIT", "1")])
        .create()
}

#[laravel::test(app = limited_app)]
async fn a_rate_limited_answer_has_the_version_header(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let token = token(&user, &["projects:read"]).await;

    app.get("/api/v1/me").token(&token).await.assert_ok();
    app.get("/api/v1/me")
        .token(&token)
        .await
        .assert_status(429)
        .assert_header_present("retry-after")
        .assert_header("mothtrap-version", "9.8.7");

    Ok(())
}
