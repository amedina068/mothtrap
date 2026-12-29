//! `install` and `demo`, as `InstallCommandTest`, `InstallWithTokenTest` and
//! `DemoCommandTest` of the PHP app.

mod cli_support;

use app::models::{
    Event, Issue, IssueStatus, KeyKind, Level, Organization, OrganizationUser, PersonalAccessToken, Project, ProjectId,
    ProjectKey, User,
};
use app::services::api_tokens::default_abilities;
use app::support::event_payload;
use cli_support::{is_mothtrap_key, run_json};
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const OWNER: [&str; 2] = ["--name=Test", "--email=test@example.com"];

fn install(extra: &[&'static str]) -> Vec<&'static str> {
    let mut arguments = vec!["install"];
    arguments.extend(OWNER);
    arguments.extend(extra);
    arguments
}

#[laravel::test]
async fn it_creates_the_owner_the_organization_and_a_first_project(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &install(&["--organization=Acme"])).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "created");

    let owner = User::query()
        .filter(User::email.eq("test@example.com"))
        .first()
        .await?
        .unwrap();
    assert!(owner.is_owner);
    assert!(owner.email_verified_at.is_some());
    let organization = Organization::query().first().await?.unwrap();
    assert_eq!(
        (organization.name.as_str(), organization.slug.as_str()),
        ("Acme", "acme")
    );
    let membership = OrganizationUser::query().first().await?.unwrap();
    assert_eq!(membership.role.as_str(), "owner");
    let project = Project::query().first().await?.unwrap();
    assert_eq!(project.organization_id, organization.id);
    let keys = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .get()
        .await?;
    assert_eq!(keys.iter().filter(|key| key.kind == KeyKind::Rustybar).count(), 2);
    assert!(keys.iter().all(|key| key.kind == KeyKind::Rustybar));

    let data = &json["data"];
    assert_eq!(
        data["owner"],
        json!({ "id": owner.id, "name": "Test", "email": "test@example.com" })
    );
    assert_eq!(
        data["organization"],
        json!({ "id": organization.id, "name": "Acme", "slug": "acme" })
    );
    assert_eq!(data["project"]["id"], project.id.get());
    assert_eq!(data["project"]["mothtrap"]["url"], "http://localhost");
    assert!(is_mothtrap_key(
        data["project"]["mothtrap"]["server_key"].as_str().unwrap(),
        "mts_"
    ));
    assert!(is_mothtrap_key(
        data["project"]["mothtrap"]["browser_key"].as_str().unwrap(),
        "mtp_"
    ));
    assert!(data["project"].get("dsn").is_none());
    assert!(data["project"].get("rollbar").is_none());
    assert!(data["next_steps"]["mothtrap"].is_string());
    assert!(data["next_steps"].get("sentry").is_none());
    assert!(data["next_steps"].get("rollbar").is_none());
    assert!(
        data["login_url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/login/link/")
    );
    assert_eq!(data["login_url_expires_in_minutes"], 15);
    assert_eq!(data["app_url"], "http://localhost");
    assert!(data.get("token").is_none());
    assert!(data.get("connect").is_none());

    Ok(())
}

#[laravel::test]
async fn a_second_run_returns_exists_and_creates_nothing(app: Application) -> laravel::Result<()> {
    let (first, created, _) = run_json(&app, &install(&[])).await;
    let (code, json, raw) = run_json(&app, &["install", "--name=Other", "--email=other@example.com"]).await;

    assert_eq!(first, 0);
    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "exists");
    // The first run shows the server key one time. The second run has only its hint.
    let server_key = created["data"]["project"]["mothtrap"]["server_key"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(json["data"]["project"]["mothtrap"]["server_key"], Value::Null);
    assert_eq!(
        json["data"]["project"]["mothtrap"]["server_key_hint"],
        format!("mts_{}{}", "•".repeat(28), &server_key[32..])
    );
    assert!(!raw.contains(&server_key));
    let stored = ProjectKey::query()
        .filter(ProjectKey::kind.eq(KeyKind::Rustybar))
        .get()
        .await?;
    assert!(stored.iter().all(|key| key.public_key.as_str() != server_key));
    assert_eq!(json["data"]["owner"]["email"], "test@example.com");
    assert!(json["data"]["project"].is_object());
    assert_eq!(User::query().count().await?, 1);
    assert_eq!(Organization::query().count().await?, 1);
    assert_eq!(Project::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_default_organization_and_project_names(app: Application) {
    let (_, json, _) = run_json(&app, &install(&[])).await;

    assert_eq!(json["data"]["organization"]["name"], "My organization");
    assert_eq!(json["data"]["project"]["name"], "My first project");
}

#[laravel::test]
async fn prepare_creates_no_account(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &["install", "--prepare"]).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "prepared");
    assert!(json["data"]["prepared"].get("storage_link").is_some());
    assert_eq!(User::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn missing_options_and_an_invalid_email_are_bad_input(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &["install", "--name=Test"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "missing_option");

    let (code, json, _) = run_json(&app, &["install", "--name=Test", "--email=not-an-email"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_input");
    assert_eq!(json["data"]["status"], "invalid");
    assert_eq!(User::query().count().await?, 0);
    assert_eq!(Organization::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn users_without_an_owner_are_a_conflict(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    let (code, json, _) = run_json(&app, &install(&[])).await;

    assert_eq!(code, 3);
    assert_eq!(json["errors"][0]["code"], "users_without_owner");

    Ok(())
}

/// v0.9.0 removed the option `--legacy-keys`. The command refuses it and makes no account.
#[laravel::test]
async fn the_legacy_keys_option_is_refused(app: Application) -> laravel::Result<()> {
    let mut arguments = install(&["--legacy-keys"]);
    arguments.push("--json");
    let result = app.command_args(arguments).await;

    assert_ne!(result.exit_code(), 0);
    assert_eq!(ProjectKey::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_text_output_shows_the_login_link_and_the_mothtrap_keys(app: Application) {
    app.command_args(install(&[]))
        .await
        .assert_successful()
        .assert_output_contains("/login/link/")
        .assert_output_contains("MOTHTRAP_URL: http://localhost")
        .assert_output_contains("mts_")
        .assert_output_contains("mtp_")
        .assert_output_missing("@localhost/");
}

#[laravel::test]
async fn install_with_a_token_returns_created_then_exists_and_a_working_claude_line(
    app: Application,
) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &install(&["--with-token=agent"])).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "created");
    let token = json["data"]["token"].clone();
    assert_eq!(token["name"], "agent");
    assert_eq!(token["abilities"], json!(default_abilities()));

    let connect = &json["data"]["connect"];
    let keys: Vec<&str> = connect.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["mcp_url", "token_env", "env", "claude", "codex", "codex_env"]);
    assert_eq!(connect["mcp_url"], "http://localhost/mcp");
    assert_eq!(
        connect["env"],
        format!("export MOTHTRAP_TOKEN='{}'", token["value"].as_str().unwrap())
    );
    assert_eq!(
        connect["codex"],
        "codex mcp add mothtrap --url http://localhost/mcp --bearer-token-env-var MOTHTRAP_CODEX_TOKEN"
    );
    assert!(connect["codex_env"].as_str().unwrap().starts_with(&format!(
        "export MOTHTRAP_CODEX_TOKEN='{}' && ",
        token["value"].as_str().unwrap()
    )));
    tools_list_answers_for(
        &app,
        connect["claude"].as_str().unwrap(),
        token["value"].as_str().unwrap(),
    )
    .await;

    let (code, json, _) = run_json(&app, &install(&["--with-token=agent"])).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["status"], "exists");
    assert_eq!(User::query().count().await?, 1);
    assert_ne!(json["data"]["token"]["value"], token["value"]);
    tools_list_answers_for(
        &app,
        json["data"]["connect"]["claude"].as_str().unwrap(),
        json["data"]["token"]["value"].as_str().unwrap(),
    )
    .await;
    assert_eq!(PersonalAccessToken::query().count().await?, 2);

    Ok(())
}

/// Runs the `claude mcp add` line the way Claude Code does: the URL is the argument after the
/// server name, and the header takes the token from `MOTHTRAP_TOKEN`.
async fn tools_list_answers_for(app: &Application, claude_line: &str, token: &str) {
    let prefix = "claude mcp add --scope user --transport http mothtrap ";
    let suffix = " --header \"Authorization: Bearer ${MOTHTRAP_TOKEN}\"";
    assert!(
        claude_line.starts_with(prefix) && claude_line.ends_with(suffix),
        "{claude_line}"
    );

    let url = &claude_line[prefix.len()..claude_line.len() - suffix.len()];
    let path = url.trim_start_matches("http://localhost");
    let response = app
        .post(path)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await;
    response.assert_ok();

    let body: Value = serde_json::from_str(&response.text()).expect("JSON");
    let names: Vec<&str> = body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();

    for name in ["list-issues", "get-issue", "resolve-issue"] {
        assert!(names.contains(&name), "{name}");
    }
}

#[laravel::test]
async fn install_without_a_token_and_an_empty_token_name(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &install(&["--with-token= "])).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "invalid_token_name");

    let (_, json, _) = run_json(&app, &install(&[])).await;
    assert!(json["data"].get("token").is_none());
    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    app.command_args(install(&["--with-token=agent"]))
        .await
        .assert_successful()
        .assert_output_contains("export MOTHTRAP_TOKEN=")
        .assert_output_contains("claude mcp add --scope user --transport http mothtrap");

    Ok(())
}

#[laravel::test]
async fn demo_seeds_a_demo_organization(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &["demo", "--password=a-demo-password"]).await;

    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["status"], "created");
    assert_eq!(json["data"]["projects"], 2);
    assert!(json["data"]["issues"].as_u64().unwrap() >= 25);
    assert_eq!(json["data"]["password"], "a-demo-password");
    assert!(json["data"]["login_url"].as_str().unwrap().contains("/login/link/"));

    let organization = Organization::query()
        .filter(Organization::slug.eq("example-demo"))
        .first()
        .await?
        .unwrap();
    let projects: Vec<ProjectId> = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .pluck(Project::id)
        .await?;
    let issues = Issue::query()
        .filter(Issue::project_id.is_in(projects.clone()))
        .get()
        .await?;

    for status in [IssueStatus::Unresolved, IssueStatus::Resolved, IssueStatus::Muted] {
        assert!(issues.iter().any(|issue| issue.status == status), "{status:?}");
    }

    for level in [Level::Fatal, Level::Error, Level::Warning, Level::Info, Level::Debug] {
        assert!(issues.iter().any(|issue| issue.level == level), "{level:?}");
    }

    assert!(issues.iter().any(|issue| issue.is_regression));
    assert!(db::table("issue_hourly_counts").count().await? > 0);
    assert!(db::table("event_tags").count().await? > 0);

    // Each name and address uses example.com.
    for email in User::query().pluck(User::email).await? {
        assert!(email.ends_with("@example.com"), "{email}");
    }

    // Each stored payload decodes, and its event id is the column value. Each payload is an event of
    // a Mothtrap SDK, with the source of the ingest and the fields of the model.
    let mut linked = false;

    for event in Event::query().get().await? {
        let payload = Value::Object(event_payload::decode(&event.payload).expect("the payload decodes"));
        assert_eq!(payload["event_id"], event.event_id.to_string());
        let sdk = payload["sdk"]["name"].as_str().unwrap_or_default();
        assert!(sdk.starts_with("mothtrap."), "{sdk}");
        assert_eq!(
            payload["source"],
            json!({ "protocol": "rustybar", "endpoint": "batch" })
        );
        let exceptions = payload["exception"]["values"].as_array().cloned().unwrap_or_default();
        linked |= exceptions.iter().any(|exception| {
            let mechanism = &exception["mechanism"];
            mechanism["source"].is_string() && mechanism["parent_id"].is_u64() && mechanism["exception_id"].is_u64()
        });
        serde_json::from_value::<ingest_core::model::Event>(payload).expect("a model event");
    }

    assert!(linked, "one demo event has linked exceptions of protocol 1.3");

    // The issue pages of the dashboard read the rows in the format of the ingest.
    let owner = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .unwrap();
    let project = Project::find(projects[0]).await?.unwrap();
    let issue = issues.iter().find(|issue| issue.project_id == project.id).unwrap();

    app.get(format!("/projects/{}/issues", project.id))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get(format!("/projects/{}/issues/{}", project.id, issue.id))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_demo_issues_have_the_filter_pairs_of_their_events(app: Application) -> laravel::Result<()> {
    run_json(&app, &["demo"]).await;

    for (column, table) in [("environment", "issue_environments"), ("release", "issue_releases")] {
        let missing = db::table("events")
            .filter(!db::exists(
                db::table(table)
                    .filter(col(format!("{table}.issue_id")).eq(col("events.issue_id")))
                    .filter(col(format!("{table}.project_id")).eq(col("events.project_id")))
                    .filter(col(format!("{table}.{column}")).eq(col(format!("events.{column}")))),
            ))
            .count()
            .await?;

        assert!(db::table(table).count().await? > 0, "{table}");
        assert_eq!(missing, 0, "events with no pair in {table}");
    }

    let without_last_release = db::table("issues")
        .filter(!db::exists(
            db::table("issue_releases")
                .filter(col("issue_releases.issue_id").eq(col("issues.id")))
                .filter(col("issue_releases.release").eq(col("issues.last_release"))),
        ))
        .count()
        .await?;
    assert_eq!(without_last_release, 0);

    Ok(())
}

#[laravel::test]
async fn a_second_demo_run_is_a_conflict_and_fresh_seeds_again(app: Application) -> laravel::Result<()> {
    run_json(&app, &["demo"]).await;

    let (code, json, _) = run_json(&app, &["demo"]).await;
    assert_eq!(code, 3);
    assert_eq!(json["errors"][0]["code"], "demo_exists");
    assert_eq!(json["data"]["status"], "exists");

    let (code, json, _) = run_json(&app, &["demo", "--fresh"]).await;
    assert_eq!(code, 0);
    assert!(
        json["data"]["password"].is_null(),
        "the owner exists, so no password shows"
    );
    assert_eq!(
        Organization::query()
            .filter(Organization::slug.eq("example-demo"))
            .count()
            .await?,
        1
    );

    Ok(())
}

/// The login form makes the email lowercase, so the stored email must be lowercase too.
#[laravel::test]
async fn the_owner_email_is_stored_in_lowercase(app: Application) -> laravel::Result<()> {
    let (code, json, _) = run_json(&app, &["install", "--name=Ada", "--email=Ada@Example.com"]).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["owner"]["email"], "ada@example.com");
    assert_eq!(User::query().first().await?.unwrap().email, "ada@example.com");

    Ok(())
}

#[laravel::test]
async fn the_demo_owner_logs_in_with_an_email_with_capital_letters(app: Application) -> laravel::Result<()> {
    let (code, _, _) = run_json(&app, &["demo", "--email=Ana@Example.com", "--password=a-demo-password"]).await;
    assert_eq!(code, 0);
    let owner = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .expect("the demo owner");

    app.post("/login")
        .form([("email", "Ana@Example.com"), ("password", "a-demo-password")])
        .await
        .assert_authenticated_as(&owner);

    Ok(())
}
