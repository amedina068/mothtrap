//! `mcp:connect`, `user:*`, `project:*` and the envelope of each agent
//! command, as `AgentCommandsTest` of the PHP app.

mod cli_support;

use app::models::{KeyKind, KeyScope, KeyValue, Organization, Project, ProjectId, ProjectKey, User};
use app::services::{api_tokens, two_factor};
use cli_support::{first_project, is_mothtrap_key, is_server_key_hint, owner, run_json};
use laravel::hash;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn named_container_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_CONTAINER", "mothtrap-dogfood")
        .create()
}

#[laravel::test]
async fn mcp_connect_names_the_default_container(app: Application) -> laravel::Result<()> {
    owner().await?;

    let (_, json, _) = run_json(&app, &["mcp:connect", "--client=claude"]).await;
    assert_eq!(
        json["data"]["admin"]["stdio"],
        "ssh <host> docker exec -i mothtrap mothtrap mcp:start mothtrap-admin"
    );

    Ok(())
}

#[laravel::test(app = named_container_app)]
async fn mcp_connect_names_the_container_of_mothtrap_container(app: Application) -> laravel::Result<()> {
    owner().await?;

    let (_, json, _) = run_json(&app, &["mcp:connect", "--client=claude"]).await;
    assert_eq!(
        json["data"]["admin"]["stdio"],
        "ssh <host> docker exec -i mothtrap-dogfood mothtrap mcp:start mothtrap-admin"
    );
    app.command("mcp:connect")
        .await
        .assert_successful()
        .assert_output_contains("docker exec -i mothtrap-dogfood mothtrap mcp:start mothtrap-admin");

    Ok(())
}

#[laravel::test]
async fn mcp_connect_prints_the_line_of_each_client(app: Application) -> laravel::Result<()> {
    owner().await?;

    let (code, json, _) = run_json(&app, &["mcp:connect", "--client=claude"]).await;
    assert_eq!(code, 0);
    assert_eq!(
        json["data"]["command"],
        "claude mcp add --scope user --transport http mothtrap http://localhost/mcp --header \"Authorization: Bearer ${MOTHTRAP_TOKEN}\""
    );
    assert!(json["data"]["token"].is_null());
    assert!(
        json["data"]["admin"]["claude"]
            .as_str()
            .unwrap()
            .contains("mcp:start mothtrap-admin")
    );

    let (_, json, _) = run_json(&app, &["mcp:connect", "--client=codex"]).await;
    assert_eq!(
        json["data"]["command"],
        "codex mcp add mothtrap --url http://localhost/mcp --bearer-token-env-var MOTHTRAP_CODEX_TOKEN"
    );
    assert_eq!(json["data"]["token_env"], "MOTHTRAP_CODEX_TOKEN");
    assert!(
        json["data"]["config_toml"]
            .as_str()
            .unwrap()
            .contains("bearer_token_env_var = \"MOTHTRAP_CODEX_TOKEN\"")
    );
    assert!(
        json["data"]["config_toml"]
            .as_str()
            .unwrap()
            .contains("[mcp_servers.mothtrap]")
    );

    let (_, json, _) = run_json(&app, &["mcp:connect", "--client=cursor"]).await;
    assert_eq!(
        json["data"]["config"]["mcpServers"]["mothtrap"]["url"],
        "http://localhost/mcp"
    );
    assert_eq!(
        json["data"]["config"]["mcpServers"]["mothtrap"]["headers"]["Authorization"],
        "Bearer ${env:MOTHTRAP_CURSOR_TOKEN}"
    );

    let (code, json, _) = run_json(&app, &["mcp:connect", "--client=vim"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_client");

    app.command("mcp:connect")
        .await
        .assert_successful()
        .assert_output_contains("export MOTHTRAP_TOKEN='<token>'")
        .assert_output_contains("claude mcp add --scope user --transport http mothtrap");

    // `token:create` makes a token with all the abilities and no expiry, so the hint does not
    // name it.
    for client in ["claude", "codex", "cursor", "json"] {
        let argument = format!("--client={client}");
        let result = app.command_args(["mcp:connect", argument.as_str()]).await;
        result.assert_successful().assert_output_contains(&format!(
            "To make one, open http://localhost/settings/agents, or run docker exec mothtrap mothtrap mcp:connect --client={client} --token=new."
        ));
        assert!(!result.output().contains("token:create"), "{client}");
    }

    Ok(())
}

/// The product server is in each Claude Code session, so the admin server needs its own session.
#[laravel::test]
async fn mcp_connect_keeps_the_admin_server_in_its_own_session(app: Application) -> laravel::Result<()> {
    owner().await?;

    let result = app.command("mcp:connect").await;
    result
        .assert_successful()
        .assert_output_contains("Do not use mothtrap-admin in a session that has mothtrap.")
        .assert_output_contains("claude --strict-mcp-config --mcp-config '{\"mcpServers\":{\"mothtrap-admin\":");
    assert!(
        !result.output().contains("claude mcp add mothtrap-admin"),
        "{}",
        result.output()
    );

    Ok(())
}

#[laravel::test]
async fn mcp_connect_with_a_new_token_puts_the_token_in_the_output(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let (code, json, _) = run_json(&app, &["mcp:connect", "--client=json", "--token=new"]).await;

    assert_eq!(code, 0);
    let value = json["data"]["token"]["value"].as_str().unwrap();
    assert_eq!(json["data"]["token"]["name"], "mcp-json");
    assert_eq!(
        json["data"]["config"]["mcpServers"]["mothtrap"]["headers"]["Authorization"],
        format!("Bearer {value}")
    );
    assert_eq!(json["data"]["env"], format!("export MOTHTRAP_AGENT_TOKEN='{value}'"));
    assert!(
        json["data"]["save_env"]
            .as_str()
            .unwrap()
            .starts_with(&format!("export MOTHTRAP_AGENT_TOKEN='{value}' && printf "))
    );
    assert_eq!(
        json["data"]["token"]["abilities"],
        serde_json::json!(["issues:read", "issues:write", "projects:read", "releases:read"])
    );
    let token = api_tokens::authenticate(value).await?.unwrap();
    assert_eq!(token.user.id, owner.id);
    for ability in ["issues:delete", "projects:write", "releases:write"] {
        assert!(!token.allows(ability), "{ability}");
    }

    let (code, json, _) = run_json(&app, &["mcp:connect", "--token=old"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_token_option");

    Ok(())
}

#[laravel::test]
async fn the_agent_token_of_mcp_connect_cannot_change_a_project(app: Application) -> laravel::Result<()> {
    owner().await?;
    let project = Project::query().first().await?.expect("a project");
    let (_, json, _) = run_json(&app, &["mcp:connect", "--client=json", "--token=new"]).await;
    let value = json["data"]["token"]["value"].as_str().unwrap().to_owned();
    let path = format!("/api/v1/projects/{}", project.id);

    app.get(&path).token(&value).await.assert_ok();
    app.patch(&path)
        .token(&value)
        .json(serde_json::json!({ "name": "Taken" }))
        .await
        .assert_status(403);

    let unchanged = Project::find(project.id).await?.expect("the project");
    assert_eq!(unchanged.name, project.name);

    Ok(())
}

#[laravel::test]
async fn user_list_shows_the_users_and_their_organizations(app: Application) -> laravel::Result<()> {
    owner().await?;
    create!(User::factory() {
        name: "Second Person",
        email: "second@example.com",
    })
    .await?;

    let (code, json, _) = run_json(&app, &["user:list"]).await;
    assert_eq!(code, 0);
    let users = json["data"]["users"].as_array().unwrap();
    let emails: Vec<&str> = users.iter().map(|user| user["email"].as_str().unwrap()).collect();
    assert_eq!(emails, ["owner@example.com", "second@example.com"]);
    let keys: Vec<&str> = users[0].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "id",
            "name",
            "email",
            "is_owner",
            "email_verified",
            "two_factor",
            "organizations",
            "created_at"
        ]
    );
    assert_eq!(users[0]["is_owner"], true);
    assert_eq!(users[0]["organizations"][0]["role"], "owner");

    let (_, json, _) = run_json(&app, &["user:list", "--search=second"]).await;
    assert_eq!(json["data"]["users"].as_array().unwrap().len(), 1);
    assert_eq!(json["data"]["users"][0]["email"], "second@example.com");

    // A percent sign is text, not a wildcard.
    let (_, json, _) = run_json(&app, &["user:list", "--search=%"]).await;
    assert_eq!(json["data"]["users"], json!([]));

    app.command("user:list")
        .await
        .assert_successful()
        .assert_output_contains("second@example.com")
        .assert_output_contains("Verified")
        .assert_output_contains("Acme (owner)");

    Ok(())
}

#[laravel::test]
async fn user_password_returns_a_one_time_reset_link_and_no_password(app: Application) -> laravel::Result<()> {
    let mut owner = owner().await?;
    let secret = two_factor::encrypt("secret")?;
    update!(owner {
        two_factor_secret: Some(secret),
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;

    let (code, json, _) = run_json(&app, &["user:password", "owner@example.com", "--reset-two-factor"]).await;

    assert_eq!(code, 0);
    let data = &json["data"];
    assert_eq!(data["user"], json!({ "id": owner.id, "email": "owner@example.com" }));
    assert_eq!(data["expires_in_minutes"], 60);
    assert_eq!(data["two_factor_reset"], true);
    let url = data["reset_url"].as_str().unwrap();
    assert!(url.starts_with("http://localhost/reset-password/"), "{url}");
    assert!(User::find(owner.id).await?.unwrap().two_factor_secret.is_none());

    // The link sets a new password one time on the reset page.
    let token = url
        .trim_start_matches("http://localhost/reset-password/")
        .split('?')
        .next()
        .unwrap();
    app.post("/reset-password")
        .form([
            ("token", token),
            ("email", "owner@example.com"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/login");
    assert!(hash::check("new-password", &User::find(owner.id).await?.unwrap().password).await);

    let (code, json, _) = run_json(&app, &["user:password", "nobody@example.com"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "user_not_found");

    Ok(())
}

#[laravel::test]
async fn user_password_has_no_password_option(app: Application) {
    let result = app
        .command_args(["user:password", "owner@example.com", "--password=x"])
        .await;

    assert_ne!(result.exit_code(), 0);
}

#[laravel::test]
async fn project_create_returns_the_mothtrap_keys(app: Application) -> laravel::Result<()> {
    owner().await?;
    let (code, json, _) = run_json(&app, &["project:create", "--name=Checkout", "--platform=php"]).await;

    // A new project gets a server key and a browser key. v0.9.0 removed the Sentry and Rollbar
    // fields.
    assert_eq!(code, 0);
    let project = &json["data"]["project"];
    assert_eq!(project["mothtrap"]["url"], "http://localhost");
    assert!(is_mothtrap_key(
        project["mothtrap"]["server_key"].as_str().unwrap(),
        "mts_"
    ));
    assert!(is_mothtrap_key(
        project["mothtrap"]["browser_key"].as_str().unwrap(),
        "mtp_"
    ));
    // The create answer has the full server key one time, and its hint.
    let server_key = project["mothtrap"]["server_key"].as_str().unwrap().to_owned();
    assert_eq!(
        project["mothtrap"]["server_key_hint"],
        format!("mts_{}{}", "•".repeat(28), &server_key[32..])
    );
    let slug = project["slug"].as_str().unwrap().to_owned();
    let (_, keys, raw) = run_json(&app, &["project:keys", &slug]).await;
    assert_eq!(keys["data"]["mothtrap"]["server_key"], Value::Null);
    assert!(!raw.contains(&server_key), "the CLI shows a server key one time");
    assert!(project.get("dsn").is_none());
    assert!(project.get("rollbar").is_none());

    let (code, json, _) = run_json(&app, &["project:create", "--name=Billing API", "--platform=php"]).await;

    assert_eq!(code, 0);
    let project = &json["data"]["project"];
    assert_eq!(project["name"], "Billing API");
    assert_eq!(project["slug"], "billing-api");
    assert_eq!(project["platform"], "php");
    assert_eq!(project["organization"]["slug"], "acme");
    assert!(is_mothtrap_key(
        project["mothtrap"]["server_key"].as_str().unwrap(),
        "mts_"
    ));
    let id = project["id"].as_i64().unwrap();
    assert_eq!(
        Project::find(ProjectId::new(id)).await?.unwrap().platform.as_deref(),
        Some("php")
    );

    let (code, json, _) = run_json(&app, &["project:create", "--platform=php"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "missing_option");

    // v0.9.0 removed the option --legacy-keys.
    let result = app
        .command_args(["project:create", "--name=Old", "--legacy-keys", "--json"])
        .await;
    assert_ne!(result.exit_code(), 0);

    let (code, json, _) = run_json(&app, &["project:create", "--name=X", "--organization=nope"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "organization_not_found");

    let (code, json, _) = run_json(&app, &["project:create", "--name=X", "--platform=Not A Platform!"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_project");

    Ok(())
}

#[laravel::test]
async fn project_create_picks_the_organization_by_slug(app: Application) -> laravel::Result<()> {
    owner().await?;
    let other = create!(Organization {
        name: "Beta",
        slug: "beta"
    })
    .await?;

    let (_, json, _) = run_json(&app, &["project:create", "--name=Web", "--organization=beta"]).await;

    assert_eq!(json["data"]["project"]["organization"]["id"], other.id.get());

    Ok(())
}

#[laravel::test]
async fn a_new_instance_has_no_organization_for_a_project(app: Application) {
    let (code, json, _) = run_json(&app, &["project:create", "--name=Web"]).await;

    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "no_organization");
}

#[laravel::test]
async fn project_list_and_project_keys(app: Application) -> laravel::Result<()> {
    owner().await?;
    // The Sentry key and the Rollbar token of v0.8.0 and older stay in the table, but the CLI
    // does not show them.
    for (name, kind, scope) in [
        ("Default", KeyKind::Sentry, None),
        ("Server token", KeyKind::Rollbar, Some(KeyScope::PostServerItem)),
    ] {
        create!(ProjectKey {
            project_id: first_project().await?.id,
            name: name,
            kind: kind,
            public_key: KeyValue::from(app::services::random::hex(16)?),
            scope: scope,
        })
        .await?;
    }

    let (code, json, _) = run_json(&app, &["project:list"]).await;
    assert_eq!(code, 0);
    let projects = json["data"]["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0]["name"], "Shop");
    assert!(projects[0].get("dsn").is_none());
    assert_eq!(projects[0]["mothtrap"]["server_key"], Value::Null);
    assert!(is_server_key_hint(&projects[0]["mothtrap"]["server_key_hint"]));
    assert!(projects[0].get("rollbar").is_none());
    assert_eq!(projects[0]["unresolved_issues"], 0);

    let (code, json, _) = run_json(&app, &["project:list", "--organization=nope"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "organization_not_found");

    let id = first_project().await?.id.to_string();

    for reference in ["shop", id.as_str(), "acme/shop"] {
        let (code, json, _) = run_json(&app, &["project:keys", reference]).await;

        assert_eq!(code, 0, "{reference}");
        let mut kinds: Vec<&str> = json["data"]["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| key["kind"].as_str().unwrap())
            .collect();
        kinds.sort_unstable();
        assert_eq!(kinds, ["rustybar", "rustybar"]);
        assert!(json["data"].get("rollbar").is_none());
        let mothtrap_key = |scope: &str| {
            json["data"]["keys"]
                .as_array()
                .unwrap()
                .iter()
                .find(|key| key["kind"] == "rustybar" && key["scope"] == scope)
                .unwrap()["public_key"]
                .clone()
        };
        // The database holds only the digest of the server key: the CLI shows its hint.
        assert_eq!(
            json["data"]["mothtrap"],
            json!({
                "url": "http://localhost",
                "server_key": null,
                "server_key_hint": mothtrap_key("server"),
                "browser_key": mothtrap_key("browser"),
                "browser_key_allowed_origins": [],
            })
        );
        assert!(is_server_key_hint(&mothtrap_key("server")));
        assert!(is_mothtrap_key(mothtrap_key("browser").as_str().unwrap(), "mtp_"));
        assert!(!json.to_string().contains(":sha256:"), "the digest never goes out");
        assert!(!json.to_string().contains("\"dsn\""), "a key has no DSN");
    }

    let (code, json, _) = run_json(&app, &["project:keys", "missing"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "project_not_found");

    app.command("project:list")
        .await
        .assert_successful()
        .assert_output_contains("shop");
    app.command("project:keys shop")
        .await
        .assert_successful()
        .assert_output_contains("Mothtrap URL (MOTHTRAP_URL): http://localhost");

    Ok(())
}

#[laravel::test]
async fn setup_url_has_the_json_envelope(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &["setup-url"]).await;
    assert_eq!(code, 0);
    assert_eq!(json["data"]["setup_needed"], true);
    let url = json["data"]["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with("http://localhost/setup?token="), "{url}");
    assert_eq!(url, app::services::instance_setup::url()?);

    app.command("setup-url")
        .await
        .assert_successful()
        .assert_output_contains(&url);

    owner().await?;

    let (code, json, _) = run_json(&app, &["setup-url"]).await;
    assert_eq!(code, 0);
    assert_eq!(json["data"], json!({ "setup_needed": false, "url": null }));

    Ok(())
}

#[laravel::test]
async fn every_agent_command_accepts_json(app: Application) -> laravel::Result<()> {
    owner().await?;
    let commands: [&[&str]; 16] = [
        &["status"],
        &["doctor"],
        &["setup-url"],
        &["install", "--prepare"],
        &["token:list"],
        &["token:create", "--name=agent"],
        &["token:revoke", "9999"],
        &["user:list"],
        &["user:password", "owner@example.com"],
        &["user:sso", "owner@example.com"],
        &["project:list"],
        &["project:keys", "shop"],
        &["project:create", "--name=Web"],
        &["mcp:connect"],
        &["events:prune"],
        &["issues:unmute"],
    ];
    let _http = laravel::http::client::fake();

    for arguments in commands {
        let (_, json, _): (u8, Value, String) = run_json(&app, arguments).await;

        assert_eq!(json["command"], arguments[0]);
    }

    Ok(())
}
