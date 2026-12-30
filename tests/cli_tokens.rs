//! `token:create`, `token:list` and `token:revoke`, as
//! `TokenCommandsTest` of the PHP app.

mod cli_support;

use app::models::{PersonalAccessToken, User};
use app::services::api_tokens;
use cli_support::{first_project, owner, run_json};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[laravel::test]
async fn create_gives_the_first_owner_every_product_ability_but_the_delete_by_default(
    app: Application,
) -> laravel::Result<()> {
    let owner = owner().await?;
    let (code, json, _) = run_json(&app, &["token:create", "--name=agent"]).await;

    assert_eq!(code, 0);
    let token = &json["data"]["token"];
    assert_eq!(
        token["abilities"],
        json!([
            "issues:read",
            "issues:write",
            "projects:read",
            "projects:write",
            "releases:read",
            "releases:write"
        ])
    );
    assert_eq!(token["user"], json!({ "id": owner.id, "email": "owner@example.com" }));
    assert!(token["expires_at"].is_null());

    let found = api_tokens::authenticate(token["value"].as_str().unwrap())
        .await?
        .expect("the token works");
    assert_eq!(found.user.id, owner.id);

    Ok(())
}

#[laravel::test]
async fn create_accepts_a_list_of_abilities_and_an_expiry(app: Application) -> laravel::Result<()> {
    owner().await?;
    let (code, json, _) = run_json(
        &app,
        &[
            "token:create",
            "--name=reader",
            "--abilities=issues:read, projects:read",
            "--expires=30d",
        ],
    )
    .await;

    assert_eq!(code, 0);
    assert_eq!(
        json["data"]["token"]["abilities"],
        json!(["issues:read", "projects:read"])
    );
    assert!(json["data"]["token"]["expires_at"].is_string());

    let (_, json, _) = run_json(&app, &["token:create", "--name=writer", "--abilities=issues:write"]).await;
    assert_eq!(
        json["data"]["token"]["abilities"],
        json!(["issues:read", "issues:write"])
    );

    Ok(())
}

#[laravel::test]
async fn create_refuses_an_unknown_or_an_admin_ability_and_a_bad_expiry(app: Application) -> laravel::Result<()> {
    owner().await?;
    let member = User::factory().create().await?;
    let member_option = format!("--user={}", member.email);
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["--abilities=instance_admin,issues:read"], "other abilities"),
        (vec!["--abilities=admin"], "Unknown ability"),
        (vec!["--abilities=*"], "Unknown ability"),
        (vec!["--abilities=instance_admin", &member_option], "owner"),
        (vec!["--abilities=instance_admin", "--expires=30d"], "7 days"),
        (vec!["--expires=soon"], "not valid"),
        (vec!["--expires=2001-01-01"], "future"),
    ];

    for (options, text) in cases {
        let mut arguments = vec!["token:create", "--name=ops"];
        arguments.extend(options);
        let (code, json, _) = run_json(&app, &arguments).await;

        assert_eq!(code, 2, "{text}");
        assert_eq!(json["errors"][0]["code"], "invalid_token_request");
        assert!(
            json["errors"][0]["message"].as_str().unwrap().contains(text),
            "{text}: {json}"
        );
    }

    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_instance_admin_token_is_for_an_owner_only_and_expires_soon(app: Application) -> laravel::Result<()> {
    owner().await?;
    let (code, json, _) = run_json(&app, &["token:create", "--name=ops", "--abilities=instance_admin"]).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["token"]["abilities"], json!(["instance_admin"]));
    assert!(json["data"]["token"]["expires_at"].is_string());

    Ok(())
}

#[laravel::test]
async fn create_needs_a_name_and_a_known_user(app: Application) -> laravel::Result<()> {
    owner().await?;
    let (code, json, _) = run_json(&app, &["token:create"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "missing_option");

    let (code, json, _) = run_json(&app, &["token:create", "--name=x", "--user=nobody@example.com"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "user_not_found");

    Ok(())
}

#[laravel::test]
async fn a_new_instance_has_no_owner_for_a_token(app: Application) {
    let (code, json, _) = run_json(&app, &["token:create", "--name=x"]).await;

    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "no_owner");
}

#[laravel::test]
async fn list_never_shows_a_token_value(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let plain = api_tokens::create_token(&owner, "agent", &list(&["issues:read"]), None)
        .await?
        .unwrap()
        .plain_text;
    let secret = plain.split('|').nth(1).unwrap().to_owned();
    let other = User::factory().create().await?;
    api_tokens::create_token(&other, "other", &list(&["projects:read"]), None)
        .await?
        .unwrap();

    let (code, json, raw) = run_json(&app, &["token:list"]).await;
    assert_eq!(code, 0);
    let tokens = json["data"]["tokens"].as_array().unwrap();
    assert_eq!(tokens.len(), 2);
    let keys: Vec<&str> = tokens[0].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "id",
            "name",
            "user",
            "abilities",
            "last_used_at",
            "expires_at",
            "created_at"
        ]
    );
    assert!(!raw.contains(&secret));

    let (_, json, _) = run_json(&app, &["token:list", "--user=owner@example.com"]).await;
    assert_eq!(json["data"]["tokens"].as_array().unwrap().len(), 1);
    assert_eq!(json["data"]["tokens"][0]["name"], "agent");

    // The case of the email does not count.
    let (code, json, _) = run_json(&app, &["token:list", "--user=Owner@Example.com"]).await;
    assert_eq!(code, 0);
    assert_eq!(json["data"]["tokens"].as_array().unwrap().len(), 1);

    let (code, _, _) = run_json(&app, &["token:list", "--user=nobody@example.com"]).await;
    assert_eq!(code, 2);

    app.command("token:list")
        .await
        .assert_successful()
        .assert_output_contains("agent")
        .assert_output_missing(&secret);

    Ok(())
}

#[laravel::test]
async fn revoke_refuses_an_id_that_no_token_has(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let token = api_tokens::create_token(&owner, "agent", &list(&["issues:read"]), None)
        .await?
        .unwrap();
    let id = token.token.id.to_string();

    let (code, json, _) = run_json(&app, &["token:revoke", &id]).await;
    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "revoked");
    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    // A script must see a mistyped id or a second run as a failure, not as a revoke.
    for missing in [id.as_str(), "9999"] {
        let (code, json, _) = run_json(&app, &["token:revoke", missing]).await;

        assert_eq!(code, 2);
        assert_eq!(json["ok"], false);
        assert_eq!(json["errors"][0]["code"], "token_not_found");
        assert!(
            json["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains(&format!("No token has the id {missing}."))
        );
    }

    let (code, json, _) = run_json(&app, &["token:revoke", "abc"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_id");

    Ok(())
}

#[laravel::test]
async fn the_api_answers_the_same_as_the_ability_check_for_each_token(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let project = first_project().await?;
    let cases: [(&[&str], u16); 5] = [
        (&["*"], 200),
        (&[], 200),
        (&["projects:read"], 200),
        (&["issues:read"], 403),
        (&["instance_admin"], 403),
    ];

    for (index, (abilities, status)) in cases.into_iter().enumerate() {
        let token = stored_token(&owner, index, &list(abilities)).await?;

        app.get(format!("/api/v1/projects/{}", project.id))
            .token(&token)
            .header("accept", "application/json")
            .await
            .assert_status(status);

        let found = api_tokens::authenticate(&token).await?.expect("the token works");
        assert_eq!(status == 200, found.allows(api_tokens::PROJECTS_READ), "{abilities:?}");
    }

    Ok(())
}

/// A token with exactly this ability list, as Sanctum stores it. `create_token` refuses `*`.
async fn stored_token(owner: &User, index: usize, abilities: &[String]) -> laravel::Result<String> {
    let secret = format!("legacy{index}secret0123456789abcdefghijklmn");
    let token = create!(PersonalAccessToken {
        tokenable_type: api_tokens::USER_TYPE,
        tokenable_id: owner.id.get(),
        name: "legacy",
        token: api_tokens::hash(&secret),
        abilities: Some(serde_json::to_string(abilities)?),
    })
    .await?;

    Ok(format!("{}|{secret}", token.id))
}

#[laravel::test]
async fn the_cli_and_mcp_share_the_created_token_json(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let created = api_tokens::create_token(&owner, "agent", &api_tokens::default_abilities(), None)
        .await?
        .expect("a valid token request");
    let json = api_tokens::created_json(&created, &owner)?;

    assert_eq!(json["value"], created.plain_text);
    assert_eq!(json["name"], "agent");
    assert_eq!(json["user"]["email"], owner.email);
    let _ = app;

    Ok(())
}

/// The debug text of a new token never holds the plain text, so a log of it leaks no secret.
#[laravel::test]
async fn the_debug_text_of_a_new_token_hides_the_plain_text(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let created = api_tokens::create_token(&user, "agent", &[api_tokens::ISSUES_READ.to_owned()], None)
        .await?
        .expect("a valid token request");
    let text = format!("{created:?}");
    let (_, secret) = created.plain_text.split_once('|').expect("an id and a secret");

    assert!(!text.contains(secret), "{text}");
    assert!(text.contains("[redacted]"), "{text}");

    Ok(())
}

/// A duration over the range of a time span is a rule error, not a panic.
#[laravel::test]
fn a_huge_expiry_is_an_error_not_a_panic(_app: Application) {
    for value in [
        "99999999999d",
        "9223372036854775807h",
        "9223372036854775807m",
        "500000000d",
    ] {
        assert!(api_tokens::parse_expiry(Some(value)).is_err(), "{value}");
    }
    assert!(api_tokens::parse_expiry(Some("30d")).is_ok_and(|expiry| expiry.is_some()));
}
