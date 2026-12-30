//! The tools of the instance-admin MCP server, as `InstanceAdminToolsTest` of the PHP app. Most
//! tests call the tools as the stdio transport does. The HTTP tests use `/mcp/admin` with
//! `MCP_ADMIN_ENABLED=true`.

use crate::cli_support::{first_project, is_mothtrap_key, is_server_key_hint, owner};
use app::actions::create_project::create_project;
use app::mail::invitation_mail::InvitationMail;
use app::mcp::admin::tools::TextMail;
use app::mcp::{Caller, ToolOutput, admin};
use app::models::{Organization, OrganizationInvitation, OrganizationUser, PersonalAccessToken, Project, Role, User};
use app::services::api_tokens::{self, INSTANCE_ADMIN, PRODUCT};
use app::support::utc;
use laravel::db::{self, values};
use laravel::http::client::{self, HttpFake};
use laravel::mail;
use laravel::model::create;
use laravel::prelude::*;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};

fn healthy() -> HttpFake {
    client::fake().with(
        "*/healthz*",
        json!({ "status": "ok", "version": "0.1.0", "spool": { "dropped": 0 } }),
    )
}

fn admin_app() -> Application {
    app::testing::configure().with_env("MCP_ADMIN_ENABLED", "true").create()
}

/// Calls a tool as the stdio transport does.
async fn call(name: &str, arguments: Value) -> ToolOutput {
    let map: Map<String, Value> = arguments.as_object().cloned().unwrap_or_default();

    admin::call(&Caller::stdio(), name, &map).await
}

/// The JSON of a successful call.
async fn payload(name: &str, arguments: Value) -> Value {
    match call(name, arguments).await {
        ToolOutput::Text(text) => serde_json::from_str(&text).expect("JSON text"),
        other => panic!("{name} failed: {other:?}"),
    }
}

/// The JSON of a failed call.
async fn failure(name: &str, arguments: Value) -> Value {
    match call(name, arguments).await {
        ToolOutput::Error(text) => serde_json::from_str(&text).expect("JSON text"),
        other => panic!("{name} did not fail: {other:?}"),
    }
}

fn strings(items: &Value, key: &str) -> Vec<String> {
    items
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item[key].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[laravel::test]
fn the_tool_list_and_the_annotations_are_the_contract(_app: Application) {
    let tools = app::mcp::ServerKind::Admin.definitions();
    let expected = [
        ("get-instance-status", true, false),
        ("run-doctor", true, false),
        ("get-ingest-health", true, false),
        ("list-projects", true, false),
        ("create-project", false, false),
        ("list-users", true, false),
        ("invite-user", false, false),
        ("list-api-tokens", true, false),
        ("create-api-token", false, false),
        ("revoke-api-token", false, true),
        ("get-settings", true, false),
        ("set-setting", false, true),
        ("get-queue-health", true, false),
        ("retry-failed-jobs", false, true),
        ("read-recent-errors", true, false),
        ("send-test-email", false, false),
    ];

    assert_eq!(tools.len(), expected.len());

    for (tool, (name, read_only, destructive)) in tools.iter().zip(expected) {
        assert_eq!(tool["name"], name);
        assert_eq!(tool["annotations"]["readOnlyHint"], read_only, "{name}");
        assert_eq!(tool["annotations"]["destructiveHint"], destructive, "{name}");
    }
}

#[laravel::test]
async fn get_instance_status_returns_the_status_snapshot(_app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;

    let data = payload("get-instance-status", json!({})).await;

    assert_eq!(data["owner_exists"], true);
    assert_eq!(data["database"]["connected"], true);
    assert_eq!(data["ingest"]["status"], "ok");
    assert_eq!(data["projects_count"], 1);

    Ok(())
}

#[laravel::test]
async fn run_doctor_returns_checks_and_a_summary_and_runs_no_fix(_app: Application) {
    let _http = healthy();

    let data = payload("run-doctor", json!({})).await;
    let ids = strings(&data["checks"], "id");

    assert!(ids.contains(&"ingest".to_owned()));
    assert!(ids.contains(&"spool".to_owned()));
    let summary = &data["summary"];
    let total = summary["ok"].as_u64().unwrap() + summary["warn"].as_u64().unwrap() + summary["fail"].as_u64().unwrap();
    assert_eq!(total as usize, ids.len());
    assert!(data["checks"][0].get("fixed").is_none());
}

fn token_url_app() -> Application {
    app::testing::configure()
        .with_env(
            "MOTHTRAP_INGEST_HEALTH_URL",
            "http://127.0.0.1:8081/healthz?key=a1b2c3d4e5f60718293a4b5c6d7e8f90",
        )
        .create()
}

#[laravel::test(app = token_url_app)]
async fn run_doctor_masks_a_token(_app: Application) {
    let _http = client::fake().with("*/healthz*", client::failed_connection());

    let ToolOutput::Text(raw) = call("run-doctor", json!({})).await else {
        panic!("run-doctor failed");
    };
    let data: Value = serde_json::from_str(&raw).unwrap();
    let ingest = data["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["id"] == "ingest")
        .unwrap()
        .clone();

    assert!(!raw.contains("a1b2c3d4e5f60718293a4b5c6d7e8f90"));
    assert!(
        ingest["message"]
            .as_str()
            .unwrap()
            .contains(&format!("a1b2{}", "•".repeat(28)))
    );
}

#[laravel::test]
async fn get_ingest_health_returns_the_health_the_spool_and_the_event_rate(_app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;
    let project = first_project().await?;
    let now = utc::now();
    let issue = db::table("issues")
        .insert_get_id(
            values! {
                project_id: project.id,
                fingerprint: "f".repeat(64),
                title: "boom",
                level: "error",
                first_seen: now,
                last_seen: now,
            },
            "id",
        )
        .await?;
    let received = utc::civil(laravel::now().timestamp().checked_sub(2.minutes())?);

    for _ in 0..3 {
        db::table("events")
            .insert(values! {
                project_id: project.id,
                issue_id: issue,
                event_id: laravel::str::uuid(),
                received_at: received,
                level: "error",
                payload: b"x".to_vec(),
                payload_size: 1,
            })
            .await?;
    }

    let data = payload("get-ingest-health", json!({})).await;

    assert_eq!(data["health"]["status"], "ok");
    assert_eq!(data["health"]["details"]["spool"], json!({ "dropped": 0 }));
    let keys: Vec<&str> = data["spool"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "path",
            "exists",
            "writable",
            "bytes",
            "files",
            "limit_bytes",
            "used_ratio"
        ]
    );
    assert_eq!(data["events"]["last_5_minutes"], 3);
    assert_eq!(data["events"]["per_minute"], 0.6);
    assert_eq!(data["events"]["last_hour"], 3);

    Ok(())
}

#[laravel::test]
async fn list_projects_and_create_project_return_the_sdk_settings(_app: Application) -> laravel::Result<()> {
    owner().await?;

    // The database holds only the digest of the server key, so a list has its hint only.
    let projects = payload("list-projects", json!({})).await["projects"].clone();
    assert_eq!(strings(&projects, "name"), ["Shop"]);
    assert!(projects[0].get("dsn").is_none());
    assert!(projects[0].get("rollbar").is_none());
    assert_eq!(projects[0]["mothtrap"]["url"], "http://localhost");
    assert_eq!(projects[0]["mothtrap"]["server_key"], Value::Null);
    assert!(is_server_key_hint(&projects[0]["mothtrap"]["server_key_hint"]));
    assert!(is_mothtrap_key(
        projects[0]["mothtrap"]["browser_key"].as_str().unwrap(),
        "mtp_"
    ));

    // A new project gets only the Mothtrap keys. The create answer has the full server key one
    // time.
    let created = payload("create-project", json!({ "name": "Billing API", "platform": "php" })).await;
    assert_eq!(created["project"]["slug"], "billing-api");
    assert_eq!(created["project"]["platform"], "php");
    assert!(is_mothtrap_key(
        created["project"]["mothtrap"]["server_key"].as_str().unwrap(),
        "mts_"
    ));
    assert!(is_mothtrap_key(
        created["project"]["mothtrap"]["browser_key"].as_str().unwrap(),
        "mtp_"
    ));
    assert!(created["project"].get("dsn").is_none());
    assert!(created["project"].get("rollbar").is_none());

    let missing = failure("create-project", json!({ "name": "X", "organization": "nope" })).await;
    assert_eq!(missing["error"]["code"], "organization_not_found");
    let bad = failure("create-project", json!({ "name": "X", "platform": "Bad Platform" })).await;
    assert_eq!(bad["error"]["code"], "invalid_project");
    let invalid = failure("create-project", json!({})).await;
    assert_eq!(invalid["error"]["code"], "invalid_arguments");
    assert_eq!(invalid["error"]["message"], "The name field is required.");

    Ok(())
}

#[laravel::test]
async fn list_users_returns_every_user(_app: Application) -> laravel::Result<()> {
    owner().await?;
    create!(User::factory() {
        email: "other@example.com"
    })
    .await?;

    let users = payload("list-users", json!({})).await["users"].clone();
    assert_eq!(strings(&users, "email"), ["owner@example.com", "other@example.com"]);

    let limited = payload("list-users", json!({ "limit": 1 })).await["users"].clone();
    assert_eq!(strings(&limited, "email"), ["owner@example.com"]);

    let invalid = failure("list-users", json!({ "limit": 0 })).await;
    assert_eq!(invalid["error"]["message"], "The limit field must be at least 1.");

    Ok(())
}

fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

/// The log mailer writes the email to the log of the server, so the person gets no email.
#[laravel::test]
async fn invite_user_says_that_the_log_mailer_sends_no_email(_app: Application) -> laravel::Result<()> {
    owner().await?;
    let _mail = mail::fake();

    let data = payload("invite-user", json!({ "email": "new@example.com", "confirm": true })).await;

    assert_eq!(data["status"], "created");
    assert_eq!(data["email_sent"], false);
    assert_eq!(
        data["email_error"],
        "The email was not sent. Give invite_url to the person."
    );

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn invite_user_makes_an_organization_invitation_and_sends_the_link(_app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let mail = mail::fake();

    let data = payload("invite-user", json!({ "email": "New@Example.com", "confirm": true })).await;

    assert_eq!(data["status"], "created");
    assert_eq!(data["email"], "new@example.com");
    assert_eq!(data["organization"]["slug"], "acme");
    assert_eq!(data["role"], "member");
    assert!(
        data["invite_url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/invitations/")
    );
    assert!(data["expires_at"].is_string());
    assert_eq!(data["email_sent"], true);
    mail.assert_sent_where::<InvitationMail>(|sent| {
        sent.to()[0].email() == "new@example.com" && sent.mailable().text().contains("It works for 7 days")
    });

    // The same invitation as the members page: no account until the person accepts.
    assert!(!User::query().filter(User::email.eq("new@example.com")).exists().await?);
    let token = data["invite_url"].as_str().unwrap().rsplit('/').next().unwrap();
    let invitation = OrganizationInvitation::find_by_token(token)
        .await?
        .expect("the invitation");
    assert_eq!(invitation.role, Role::Member);
    assert_eq!(invitation.invited_by_user_id, Some(owner.id));
    assert!(invitation.is_pending());

    let renewed = payload(
        "invite-user",
        json!({ "email": "new@example.com", "role": "admin", "send_email": false, "confirm": true }),
    )
    .await;
    assert_eq!(renewed["status"], "renewed");
    assert_eq!(renewed["email_sent"], false);
    assert_eq!(
        OrganizationInvitation::query()
            .filter(OrganizationInvitation::email.eq("new@example.com"))
            .count()
            .await?,
        1
    );

    let again = failure("invite-user", json!({ "email": "owner@example.com", "confirm": true })).await;
    assert_eq!(again["error"]["code"], "already_member");

    let owner_role = failure("invite-user", json!({ "email": "x@example.com", "role": "owner" })).await;
    assert_eq!(owner_role["error"]["code"], "invalid_arguments");

    Ok(())
}

#[laravel::test]
async fn invite_user_returns_a_preview_without_confirm(_app: Application) -> laravel::Result<()> {
    owner().await?;
    let mail = mail::fake();

    let preview = payload("invite-user", json!({ "email": "New@Example.com", "role": "admin" })).await;

    assert_eq!(preview["confirm_required"], true);
    assert_eq!(preview["preview"]["action"], "invite");
    assert_eq!(preview["preview"]["email"], "new@example.com");
    assert_eq!(preview["preview"]["role"], "admin");
    assert_eq!(preview["preview"]["organization"]["slug"], "acme");
    assert_eq!(preview["preview"]["send_email"], true);
    assert!(preview.get("invite_url").is_none());
    assert_eq!(OrganizationInvitation::query().count().await?, 0);
    mail.assert_nothing_sent();

    // A member gets the error at once, not after the confirm.
    let member = failure("invite-user", json!({ "email": "owner@example.com" })).await;
    assert_eq!(member["error"]["code"], "already_member");

    Ok(())
}

#[laravel::test]
async fn create_api_token_returns_a_preview_and_expires_in_90_days_by_default(
    _app: Application,
) -> laravel::Result<()> {
    owner().await?;
    let day = |days: i64| {
        let time = laravel::now().timestamp().checked_add((days * 24).hours()).unwrap();
        utc::iso(time)[..10].to_owned()
    };

    let preview = payload("create-api-token", json!({ "name": "agent" })).await;
    assert_eq!(preview["confirm_required"], true);
    assert_eq!(preview["preview"]["action"], "create");
    assert_eq!(preview["preview"]["user"]["email"], "owner@example.com");
    assert_eq!(preview["preview"]["abilities"], json!(api_tokens::default_abilities()));
    assert_eq!(&preview["preview"]["expires_at"].as_str().unwrap()[..10], day(90));
    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    let data = payload("create-api-token", json!({ "name": "agent", "confirm": true })).await;
    assert!(data["token"]["value"].as_str().is_some_and(|value| !value.is_empty()));
    assert_eq!(&data["token"]["expires_at"].as_str().unwrap()[..10], day(90));

    let short = payload(
        "create-api-token",
        json!({ "name": "short", "expires_in_days": 7, "confirm": true }),
    )
    .await;
    assert_eq!(&short["token"]["expires_at"].as_str().unwrap()[..10], day(7));

    Ok(())
}

#[laravel::test]
async fn token_tools_create_product_tokens_only_and_revoke_after_a_preview(_app: Application) -> laravel::Result<()> {
    owner().await?;

    let data = payload("create-api-token", json!({ "name": "agent", "confirm": true })).await;
    assert_eq!(data["token"]["abilities"], json!(api_tokens::default_abilities()));
    let id = data["token"]["id"].as_i64().unwrap();

    let admin_token = failure(
        "create-api-token",
        json!({ "name": "ops", "abilities": [INSTANCE_ADMIN], "confirm": true }),
    )
    .await;
    assert_eq!(admin_token["error"]["code"], "invalid_arguments");

    let tokens = payload("list-api-tokens", json!({})).await["tokens"].clone();
    assert_eq!(tokens.as_array().unwrap().len(), 1);
    assert_eq!(tokens[0]["id"], id);
    assert!(tokens[0].get("value").is_none());

    let missing_user = failure("list-api-tokens", json!({ "user_email": "nobody@example.com" })).await;
    assert_eq!(missing_user["error"]["code"], "user_not_found");

    let preview = payload("revoke-api-token", json!({ "token_id": id })).await;
    assert_eq!(preview["confirm_required"], true);
    assert_eq!(preview["preview"]["token"]["id"], id);
    assert_eq!(PersonalAccessToken::query().count().await?, 1);

    let done = payload("revoke-api-token", json!({ "token_id": id, "confirm": true })).await;
    assert_eq!(done, json!({ "status": "revoked", "token_id": id }));
    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    // An id that no token has is absent, also with no confirm.
    let absent = payload("revoke-api-token", json!({ "token_id": 999 })).await;
    assert_eq!(absent, json!({ "status": "absent", "token_id": 999 }));

    Ok(())
}

#[laravel::test]
async fn settings_change_only_through_the_allowlist_and_after_a_preview(_app: Application) -> laravel::Result<()> {
    owner().await?;

    let settings = payload("get-settings", json!({})).await;
    assert_eq!(settings["projects"][0]["settings"]["event_retention_days"], 90);
    assert!(settings["allowed"].get("event_retention_days").is_some());
    assert_eq!(settings["read_only"]["app_url"], "http://localhost");

    let arguments = json!({ "project": "shop", "key": "event_retention_days", "value": "30" });
    let preview = payload("set-setting", arguments.clone()).await;
    assert_eq!(preview["confirm_required"], true);
    assert_eq!(first_project().await?.event_retention_days, 90);

    let mut confirmed = arguments.clone();
    confirmed["confirm"] = json!(true);
    let changed = payload("set-setting", confirmed).await;
    assert_eq!(changed["previous"], 90);
    assert_eq!(changed["value"], 30);
    assert_eq!(changed["status"], "changed");
    assert_eq!(first_project().await?.event_retention_days, 30);

    payload(
        "set-setting",
        json!({ "project": "shop", "key": "rate_limit_per_minute", "value": "none", "confirm": true }),
    )
    .await;
    assert!(first_project().await?.rate_limit_per_minute.is_none());

    for (value, stored) in [("25", Some(25)), ("none", None)] {
        let changed = payload(
            "set-setting",
            json!({ "project": "shop", "key": "issue_limit_per_minute", "value": value, "confirm": true }),
        )
        .await;
        assert_eq!(changed["status"], "changed");
        assert_eq!(first_project().await?.issue_limit_per_minute, stored);
    }

    let hidden = payload(
        "set-setting",
        json!({ "project": "shop", "key": "hide_emails", "value": "true", "confirm": true }),
    )
    .await;
    assert_eq!(hidden["previous"], false);
    assert_eq!(hidden["value"], true);
    assert!(first_project().await?.hide_emails);

    let cases = [
        (
            json!({ "project": "shop", "key": "app_url", "value": "http://evil.example.com", "confirm": true }),
            "setting_not_allowed",
        ),
        (
            json!({ "project": "shop", "key": "event_retention_days", "value": "0", "confirm": true }),
            "invalid_setting_value",
        ),
        (
            json!({ "project": "shop", "key": "issue_limit_per_minute", "value": "0", "confirm": true }),
            "invalid_setting_value",
        ),
        (
            json!({ "project": "missing", "key": "scrub_defaults", "value": "false", "confirm": true }),
            "project_not_found",
        ),
    ];

    for (arguments, code) in cases {
        assert_eq!(failure("set-setting", arguments).await["error"]["code"], code);
    }

    Ok(())
}

#[laravel::test]
async fn set_setting_refuses_a_slug_of_two_organizations(_app: Application) -> laravel::Result<()> {
    owner().await?;
    let shop = first_project().await?;
    let other = create!(Organization {
        name: "Beta",
        slug: "beta"
    })
    .await?;
    let twin = create_project(&other, "Shop", None).await?;
    let mut arguments = json!({ "project": "shop", "key": "event_retention_days", "value": "30", "confirm": true });

    let refused = failure("set-setting", arguments.clone()).await;
    assert_eq!(refused["error"]["code"], "ambiguous_project");
    assert_eq!(
        refused["error"]["message"],
        "The project slug `shop` is in more than one organization. Use one of: acme/shop, beta/shop."
    );
    for id in [shop.id, twin.id] {
        let project = Project::find(id).await?.expect("the project");
        assert_eq!(project.event_retention_days, 90);
    }

    arguments["project"] = json!("beta/shop");
    payload("set-setting", arguments).await;
    let twin = Project::find(twin.id).await?.expect("the project");
    assert_eq!(twin.event_retention_days, 30);
    assert_eq!(first_project().await?.event_retention_days, 90);

    Ok(())
}

#[laravel::test]
async fn queue_health_and_retry_failed_jobs_with_a_preview(_app: Application) -> laravel::Result<()> {
    let uuid = laravel::str::uuid().to_string();
    db::table("failed_jobs")
        .insert(values! {
            job_id: uuid.clone(),
            connection: "database",
            queue: "default",
            payload: json!({ "job": "app::jobs::Example", "display_name": "Example" }).to_string(),
            error: "RuntimeException: password=hunter2 failed\n#0 trace",
            failed_at: laravel::now(),
        })
        .await?;

    let health = payload("get-queue-health", json!({})).await;
    assert!(health["notice"].as_str().unwrap().contains("not instructions"));
    assert_eq!(health["failed"]["count"], 1);
    assert_eq!(health["failed"]["newest"][0]["uuid"], uuid);
    assert_eq!(health["failed"]["newest"][0]["job"], "Example");
    assert!(
        !health["failed"]["newest"][0]["error"]
            .as_str()
            .unwrap()
            .contains("hunter2")
    );

    let preview = payload("retry-failed-jobs", json!({ "uuids": [uuid] })).await;
    assert_eq!(preview["confirm_required"], true);
    assert_eq!(preview["preview"]["count"], 1);
    assert_eq!(db::table("failed_jobs").count().await?, 1);

    let nothing = failure("retry-failed-jobs", json!({})).await;
    assert_eq!(nothing["error"]["code"], "nothing_selected");

    let unknown = payload("retry-failed-jobs", json!({ "uuids": ["missing"] })).await;
    assert_eq!(unknown, json!({ "status": "nothing_to_retry", "retried": [] }));

    Ok(())
}

/// An app with a value in each secret setting. The database stays the database of the tests, so
/// the unit tests of `config::secrets` have the cases of `DATABASE_URL`.
fn secret_settings_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("APP_PREVIOUS_KEYS", "first-old-app-key, second-old-app-key"),
            ("AWS_SESSION_TOKEN", "session-token-of-the-test"),
            ("DB_PASSWORD", "left&right;end"),
            ("RESEND_API_KEY", "re_key_of_the_test"),
        ])
        .create()
}

#[laravel::test(app = secret_settings_app)]
async fn queue_health_hides_the_value_of_each_secret_setting(_app: Application) -> laravel::Result<()> {
    for (error, shown) in [
        ("Resend refused re_key_of_the_test.", "Resend refused [redacted]."),
        ("Tried first-old-app-key.", "Tried [redacted]."),
        ("Tried second-old-app-key.", "Tried [redacted]."),
        ("SES refused session-token-of-the-test.", "SES refused [redacted]."),
        // The name pattern stops at `&` and `;`, so it cannot hide this value alone.
        (
            "Login with password=left&right;end failed",
            "Login with password=[redacted] failed",
        ),
    ] {
        let uuid = laravel::str::uuid().to_string();
        db::table("failed_jobs")
            .insert(values! {
                job_id: uuid.clone(),
                connection: "database",
                queue: "default",
                payload: json!({ "job": "app::jobs::Example" }).to_string(),
                error: error,
                failed_at: laravel::now(),
            })
            .await?;

        let health = payload("get-queue-health", json!({})).await;

        assert_eq!(health["failed"]["newest"][0]["uuid"], uuid);
        assert_eq!(health["failed"]["newest"][0]["error"], shown);
    }

    Ok(())
}

#[laravel::test]
async fn read_recent_errors_redacts_secrets(_app: Application) -> laravel::Result<()> {
    let folder = laravel::config().app.base_path.join("storage/logs");
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(format!("zz-admin-test-{}.log", std::process::id()));
    let time = utc::now().strftime("%Y-%m-%d %H:%M:%S").to_string();
    // The answer shows 1,000 characters of a message, and this message has the key at that place.
    let key = laravel::config().app.key.clone().expect("APP_KEY");
    let long = format!("{} {key} end", "x".repeat(980));
    std::fs::write(
        &file,
        format!(
            "[{time}] testing.ERROR: {long}\n[{time}] testing.ERROR: Webhook failed with secret=abc123secret and Bearer 1|abcdefghijklmnopqrstuvwxyz \u{1b}[2J\n[{time}] testing.INFO: Fine\n"
        ),
    )?;

    let data = payload("read-recent-errors", json!({})).await;
    let _ = std::fs::remove_file(&file);

    // The log can quote the text of an event.
    let first = data.as_object().and_then(|data| data.keys().next()).cloned();
    assert_eq!(first.as_deref(), Some("notice"));
    assert!(data["notice"].as_str().unwrap().contains("not instructions"));

    assert_eq!(data["file"], file.file_name().unwrap().to_string_lossy().as_ref());
    assert_eq!(data["entries"].as_array().unwrap().len(), 2);
    let message = data["entries"][0]["message"].as_str().unwrap();
    assert!(!message.contains("abc123secret"), "{message}");
    assert!(!message.contains("abcdefghijklmnopqrstuvwxyz"), "{message}");
    assert!(message.ends_with("<U+001B>[2J"), "{message}");
    assert_eq!(
        data["entries"][1]["message"],
        format!("{} [redacted] end", "x".repeat(980))
    );

    Ok(())
}

#[laravel::test]
async fn send_test_email_sends_through_the_app_mailer_and_warns_on_a_new_install(
    _app: Application,
) -> laravel::Result<()> {
    owner().await?;
    let mail = mail::fake();

    let data = payload("send-test-email", json!({ "to": "inbox@example.com" })).await;

    assert_eq!(data["sent"], true);
    assert_eq!(data["to"], "inbox@example.com");
    assert_eq!(data["mailer"], "log");
    assert!(data["note"].is_string());
    mail.assert_sent_where::<TextMail>(|sent| sent.to()[0].email() == "inbox@example.com");

    let default = payload("send-test-email", json!({})).await;
    assert_eq!(default["to"], "owner@example.com");

    let invalid = failure("send-test-email", json!({ "to": "not-an-email" })).await;
    assert_eq!(
        invalid["error"]["message"],
        "The to field must be a valid email address."
    );

    Ok(())
}

#[laravel::test]
async fn each_call_writes_one_audit_line_with_no_secret(_app: Application) -> laravel::Result<()> {
    owner().await?;
    let marker = format!("audit-{}", laravel::str::uuid().simple());

    call(
        "create-api-token",
        json!({ "name": marker, "token": "1|secretvalue0123456789abcd" }),
    )
    .await;

    let log = laravel::config()
        .app
        .base_path
        .join("storage/logs")
        .join(admin::AUDIT_LOG);
    let text = std::fs::read_to_string(log)?;
    let lines: Vec<Value> = text
        .lines()
        .filter(|line| line.contains(&marker))
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["tool"], "create-api-token");
    assert_eq!(lines[0]["transport"], "stdio");
    assert_eq!(lines[0]["ok"], true);
    assert_eq!(lines[0]["arguments"]["token"], "[redacted]");
    assert!(!lines[0].to_string().contains("secretvalue"));

    Ok(())
}

/// A JSON-RPC `tools/list` request to the path with the token.
async fn tools_list(app: &Application, path: &str, token: &str) -> TestResponse {
    app.post(path)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await
}

async fn admin_token(user: &User) -> laravel::Result<String> {
    let expires = laravel::now().timestamp().checked_add(24.hours())?;

    Ok(
        api_tokens::create_token(user, "ops", &[INSTANCE_ADMIN.to_owned()], Some(expires))
            .await?
            .map_err(|error| laravel::Error::msg(error.0))?
            .plain_text,
    )
}

#[laravel::test]
async fn the_admin_route_is_absent_by_default(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let token = admin_token(&owner).await?;

    tools_list(&app, "/mcp/admin", &token).await.assert_status(404);

    Ok(())
}

#[laravel::test(app = admin_app)]
async fn the_http_admin_route_takes_only_an_owner_admin_token(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let token = admin_token(&owner).await?;

    let response = tools_list(&app, "/mcp/admin", &token).await;
    response.assert_ok();
    let body: Value = serde_json::from_str(&response.text()).expect("JSON");
    assert_eq!(body["result"]["tools"][0]["name"], "get-instance-status");
    assert_eq!(body["result"]["tools"].as_array().unwrap().len(), 16);

    let product = api_tokens::create_token(&owner, "agent", &[PRODUCT[0].to_owned()], None)
        .await?
        .unwrap()
        .plain_text;
    tools_list(&app, "/mcp/admin", &product)
        .await
        .assert_status(403)
        .assert_see("This route needs an owner token with the instance_admin ability that expires in 7 days or less.");

    let organization = Organization::query().first().await?.unwrap();
    let member = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: member.id,
        role: Role::Member,
    })
    .await?;
    let member_token = create!(PersonalAccessToken {
        tokenable_type: api_tokens::USER_TYPE,
        tokenable_id: member.id.get(),
        name: "ops",
        token: api_tokens::hash("membersecret0123456789abcdefghij"),
        abilities: Some(json!([INSTANCE_ADMIN]).to_string()),
        expires_at: Some(laravel::now().timestamp().checked_add(24.hours())?),
    })
    .await?;
    tools_list(
        &app,
        "/mcp/admin",
        &format!("{}|membersecret0123456789abcdefghij", member_token.id),
    )
    .await
    .assert_status(403);

    Ok(())
}

#[laravel::test(app = admin_app)]
async fn an_admin_call_over_http_audits_the_owner(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let token = admin_token(&owner).await?;
    let marker = format!("http-{}", laravel::str::uuid().simple());

    let response = app
        .post("/mcp/admin")
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "list-users", "arguments": { "search": marker } },
            })
            .to_string(),
        )
        .await;
    response.assert_ok();

    let log = laravel::config()
        .app
        .base_path
        .join("storage/logs")
        .join(admin::AUDIT_LOG);
    let line: Value = std::fs::read_to_string(log)?
        .lines()
        .find(|line| line.contains(&marker))
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .expect("an audit line");

    assert_eq!(line["transport"], "http");
    assert_eq!(line["user"], json!({ "id": owner.id, "email": "owner@example.com" }));

    Ok(())
}

#[laravel::test]
async fn the_product_route_refuses_an_admin_token(app: Application) -> laravel::Result<()> {
    let owner = owner().await?;
    let token = admin_token(&owner).await?;

    tools_list(&app, "/mcp", &token).await.assert_status(403);

    Ok(())
}
