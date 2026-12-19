//! `status` and `doctor`, as `StatusCommandTest` and `DoctorCommandTest` of the
//! PHP app. The health URL of the ingest goes to the fake HTTP client.

mod cli_support;

use std::path::PathBuf;

use app::ingest::config::IngestConfig;
use app::ingest::store::schema::EXPECTED_MIGRATION;
use app::models::{IssueId, ProjectId};
use app::services::{heartbeats, ingest_health};
use app::support::utc;
use cli_support::{first_project, owner, run_json};
use laravel::db::{self, col, values};
use laravel::http::client::{self, HttpFake};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A token that the output masks.
const TOKEN: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

fn healthy() -> HttpFake {
    client::fake().with(
        "*/healthz*",
        json!({ "status": "ok", "version": "0.1.0", "database": { "driver": "sqlite", "status": "ok" } }),
    )
}

/// The spool folder of an app of `spool_app`.
fn spool_folder(app: &Application) -> PathBuf {
    let dir = app.config().section::<IngestConfig>().spool_dir.clone();

    PathBuf::from(dir.expect("the app has a spool folder"))
}

/// An app with a new spool folder of 1 MiB. Each app gets a folder of its own under
/// `target/testing`, so a test cannot remove the spool of a test on another thread.
fn spool_app() -> Application {
    let testing = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/testing");
    std::fs::create_dir_all(&testing).expect("the testing folder");
    let folder = tempfile::Builder::new()
        .prefix("spool-")
        .tempdir_in(&testing)
        .expect("the spool folder")
        .keep();

    app::testing::configure()
        .with_env("MOTHTRAP_SPOOL_DIR", folder.to_string_lossy().as_ref())
        .with_env("MOTHTRAP_SPOOL_MAX_MB", "1")
        .create()
}

fn missing_spool_app() -> Application {
    let app = spool_app();
    std::fs::remove_dir_all(spool_folder(&app)).expect("the spool folder of this app");

    app
}

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// The test database refuses `APP_ENV=production`, so this app changes only the debug mode.
fn no_debug_app() -> Application {
    app::testing::configure().with_env("APP_DEBUG", "false").create()
}

fn any_proxy_app() -> Application {
    app::testing::configure().with_env("TRUSTED_PROXIES", "*").create()
}

/// An app behind a web server on the host, as `install.sh --proxy` starts it: one gateway address
/// and one network.
fn host_proxy_app() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "172.17.0.1,172.18.0.0/16")
        .create()
}

/// An app with the names of v0.4.0: `RUSTYBAR_INGEST` and `RUSTYBAR_API_RATE_LIMIT`.
fn old_env_names_app() -> Application {
    app::testing::configure()
        .with_env("RUSTYBAR_INGEST", "false")
        .with_env("RUSTYBAR_API_RATE_LIMIT", "120")
        .create()
}

fn ingest_off_app() -> Application {
    app::testing::configure().with_env("MOTHTRAP_INGEST", "false").create()
}

fn token_url_app() -> Application {
    app::testing::configure()
        .with_env(
            "MOTHTRAP_INGEST_HEALTH_URL",
            format!("http://127.0.0.1:8081/healthz?key={TOKEN}"),
        )
        .create()
}

fn checks(json: &Value) -> Vec<Value> {
    json["data"]["checks"].as_array().expect("checks").clone()
}

fn check(json: &Value, id: &str) -> Value {
    checks(json)
        .into_iter()
        .find(|check| check["id"] == id)
        .unwrap_or_else(|| panic!("no check {id}"))
}

async fn event(issue_id: IssueId, project_id: ProjectId, minutes_ago: i64) -> laravel::Result<()> {
    let received = laravel::now().timestamp().checked_sub(minutes_ago.minutes())?;
    db::table("events")
        .insert(values! {
            project_id: project_id,
            issue_id: issue_id,
            event_id: laravel::str::uuid(),
            received_at: utc::civil(received),
            level: "error",
            payload: b"x".to_vec(),
            payload_size: 1,
        })
        .await?;

    Ok(())
}

async fn issue(project_id: ProjectId) -> laravel::Result<IssueId> {
    let now = utc::now();

    db::table("issues")
        .insert_get_id(
            values! {
                project_id: project_id,
                fingerprint: "f".repeat(64),
                title: "RuntimeException: boom",
                level: "error",
                first_seen: now,
                last_seen: now,
            },
            "id",
        )
        .await
        .map(IssueId::new)
}

#[laravel::test]
async fn the_status_has_every_field_of_the_contract(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;
    let project = first_project().await?;
    let issue = issue(project.id).await?;
    event(issue, project.id, 5).await?;
    event(issue, project.id, 180).await?;

    let (code, json, _) = run_json(&app, &["status"]).await;

    assert_eq!(code, 0);
    let data = &json["data"];
    let keys: Vec<&str> = data.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "version",
            "app_url",
            "environment",
            "database",
            "ingest",
            "queue",
            "scheduler",
            "storage",
            "mail_driver",
            "cache_driver",
            "mcp",
            "owner_exists",
            "projects_count",
            "events_last_hour",
            "setup_url",
        ]
    );
    assert_eq!(data["app_url"], "http://localhost");
    assert_eq!(data["database"]["driver"], laravel::config().database.default);
    assert_eq!(data["database"]["connected"], true);
    assert_eq!(data["database"]["pending_migrations"], 0);
    assert_eq!(data["ingest"]["reachable"], true);
    assert_eq!(data["ingest"]["status"], "ok");
    assert_eq!(data["ingest"]["version"], "0.1.0");
    assert_eq!(data["ingest"]["url"], ingest_health::url());
    assert_eq!(data["mcp"]["url"], "http://localhost/mcp");
    assert_eq!(data["mcp"]["enabled"], true);
    assert_eq!(data["mcp"]["admin_stdio_command"], "mothtrap mcp:start mothtrap-admin");
    assert_eq!(data["mcp"]["admin_http_enabled"], false);
    assert_eq!(data["owner_exists"], true);
    assert_eq!(data["projects_count"], 1);
    assert_eq!(data["events_last_hour"], 1);
    assert!(data["setup_url"].is_null());
    let storage: Vec<&str> = data["storage"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(storage, ["link", "writable"]);

    Ok(())
}

#[laravel::test(app = database_queue_app)]
async fn the_heartbeats_show_in_the_status(app: Application) -> laravel::Result<()> {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["status"]).await;
    assert!(json["data"]["queue"]["heartbeat_at"].is_null());
    assert_eq!(json["data"]["queue"]["healthy"], false);
    assert_eq!(json["data"]["scheduler"]["healthy"], false);

    heartbeats::beat(heartbeats::QUEUE).await?;
    heartbeats::beat(heartbeats::SCHEDULER).await?;

    let (_, json, _) = run_json(&app, &["status"]).await;
    assert_eq!(json["data"]["queue"]["worker"], "queue:work");
    assert_eq!(json["data"]["queue"]["healthy"], true);
    assert!(json["data"]["scheduler"]["last_run_at"].is_string());
    assert_eq!(json["data"]["scheduler"]["healthy"], true);

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "queue_heartbeat")["status"], "ok");
    assert_eq!(check(&json, "scheduler_heartbeat")["status"], "ok");

    Ok(())
}

#[laravel::test]
async fn a_new_instance_shows_the_setup_url(app: Application) {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["status"]).await;

    assert_eq!(json["data"]["owner_exists"], false);
    assert!(
        json["data"]["setup_url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/setup?token=")
    );
}

#[laravel::test]
async fn an_ingest_that_does_not_answer_is_reported_and_does_not_fail_the_status(app: Application) {
    let _http = client::fake().with("*/healthz*", client::failed_connection());

    let (code, json, _) = run_json(&app, &["status"]).await;

    assert_eq!(code, 0);
    assert_eq!(json["data"]["ingest"]["reachable"], false);
    assert_eq!(json["data"]["ingest"]["status"], "unreachable");
    assert!(json["data"]["ingest"]["error"].is_string());
}

#[laravel::test(app = ingest_off_app)]
async fn an_ingest_that_is_off_is_not_called(app: Application) {
    let http = client::fake();

    let (_, json, _) = run_json(&app, &["status"]).await;

    assert_eq!(json["data"]["ingest"]["enabled"], false);
    assert_eq!(json["data"]["ingest"]["status"], "off");
    http.assert_nothing_sent();
}

#[laravel::test]
async fn the_status_text_has_one_line_for_each_part(app: Application) {
    let _http = healthy();

    let result = app.command("status").await;
    result.assert_successful();

    for label in [
        "Version",
        "Database",
        "Ingest",
        "Queue",
        "Scheduler",
        "Mail",
        "MCP",
        "Events in the last hour",
    ] {
        result.assert_output_contains(label);
    }
    result.assert_output_contains(app::services::mcp_connect::V020_CONFIG_NOTE);
    // v0.3.1 removed the storage link check. The status has no line for it.
    result.assert_output_missing("Storage link");
}

#[laravel::test(app = spool_app)]
async fn the_checks_of_a_new_install(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;

    let (code, json, _) = run_json(&app, &["doctor"]).await;
    let list = checks(&json);
    let ids: Vec<&str> = list.iter().map(|check| check["id"].as_str().unwrap()).collect();

    assert_eq!(
        ids,
        [
            "app_key",
            "database",
            "migrations",
            "schema_marker",
            "storage_writable",
            "ingest",
            "spool",
            "queue_heartbeat",
            "scheduler_heartbeat",
            "alert_dispatcher",
            "cache_store",
            "mail",
            "owner",
            "app_env",
            "app_debug",
            "trusted_proxies",
            "legacy_protocols",
            "env_names",
            "github",
        ]
    );

    for id in [
        "env_names",
        "github",
        "database",
        "migrations",
        "schema_marker",
        "ingest",
        "spool",
        "alert_dispatcher",
    ] {
        assert_eq!(check(&json, id)["status"], "ok", "{id}");
    }

    // MAIL_MAILER=log in the tests: the mail stays on this server.
    assert_eq!(check(&json, "mail")["status"], "warn");
    assert_ne!(check(&json, "mail")["fix"], "");

    let summary = &json["data"]["summary"];
    let total = summary["ok"].as_u64().unwrap() + summary["warn"].as_u64().unwrap() + summary["fail"].as_u64().unwrap();
    assert_eq!(total as usize, list.len());

    for item in &list {
        assert_eq!(item["status"] == "ok", item["fix"] == "", "{}", item["id"]);
    }

    // A warning does not change the exit code.
    let failed = list.iter().filter(|item| item["status"] == "fail").count();
    assert_eq!(code, u8::from(failed != 0));
    assert_eq!(json["errors"].as_array().unwrap().len(), failed);

    Ok(())
}

#[laravel::test(app = spool_app)]
async fn an_ingest_that_does_not_answer_fails(app: Application) {
    let _http = client::fake().with("*/healthz*", client::failed_connection());

    let (code, json, _) = run_json(&app, &["doctor"]).await;

    assert_eq!(code, 1);
    assert_eq!(check(&json, "ingest")["status"], "fail");
    assert!(
        json["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error["code"] == "ingest")
    );
}

#[laravel::test(app = spool_app)]
async fn the_spool_check_reads_the_size_and_the_limit(app: Application) {
    let _http = healthy();
    let folder = spool_folder(&app);
    std::fs::write(folder.join("segment-00000000000000000001.log"), vec![b'x'; 870_000]).unwrap();

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "spool")["status"], "warn");

    std::fs::write(folder.join("segment-00000000000000000002.log"), vec![b'x'; 200_000]).unwrap();
    // A file that is not a segment does not count.
    std::fs::write(folder.join("cursor"), vec![b'x'; 900_000]).unwrap();

    let (code, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "spool")["status"], "fail");
    assert!(check(&json, "spool")["message"].as_str().unwrap().contains("429"));
    assert_eq!(code, 1);

    let _ = std::fs::remove_dir_all(folder);
}

#[laravel::test(app = missing_spool_app)]
async fn fix_creates_a_missing_spool_folder(app: Application) {
    let _http = healthy();
    let folder = spool_folder(&app);

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "spool")["status"], "warn");
    assert!(!folder.exists());

    let (_, json, _) = run_json(&app, &["doctor", "--fix"]).await;
    assert_eq!(check(&json, "spool")["status"], "ok");
    assert_eq!(check(&json, "spool")["fixed"], true);
    assert!(folder.is_dir());
    assert!(check(&json, "ingest").get("fixed").is_none());

    let _ = std::fs::remove_dir_all(folder);
}

#[laravel::test(app = spool_app)]
async fn the_schema_marker_must_have_run(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    db::table("migrations")
        .filter(col("migration").eq(EXPECTED_MIGRATION))
        .delete()
        .await?;

    let (code, json, _) = run_json(&app, &["doctor"]).await;

    assert_eq!(code, 1);
    assert_eq!(check(&json, "schema_marker")["status"], "fail");
    assert_eq!(check(&json, "migrations")["status"], "warn");

    Ok(())
}

#[laravel::test(app = spool_app)]
async fn the_alert_dispatcher_warns_when_signals_wait(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;
    let project = first_project().await?;
    let issue = issue(project.id).await?;
    let old = laravel::now().timestamp().checked_sub(20.minutes())?;

    for created in [utc::civil(old), utc::now()] {
        db::table("issue_signals")
            .insert(values! { project_id: project.id, issue_id: issue, kind: "new_issue", created_at: created })
            .await?;
    }

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let dispatcher = check(&json, "alert_dispatcher");

    assert_eq!(dispatcher["status"], "warn");
    assert!(dispatcher["message"].as_str().unwrap().contains("1 alert signal "));
    assert!(dispatcher["fix"].as_str().unwrap().contains("mothtrap-alerts"));
    assert!(dispatcher["fix"].as_str().unwrap().contains("alerts:dispatch --loop"));

    Ok(())
}

#[laravel::test(app = token_url_app)]
async fn the_output_masks_a_token(app: Application) {
    let _http = client::fake().with("*/healthz*", client::failed_connection());
    let masked = format!("{}{}", &TOKEN[..4], "•".repeat(TOKEN.len() - 4));

    let (_, json, raw) = run_json(&app, &["doctor"]).await;
    assert!(check(&json, "ingest")["message"].as_str().unwrap().contains(&masked));
    assert!(!raw.contains(TOKEN));

    let text = app.command("doctor").await;
    assert!(!text.output().contains(TOKEN));
    assert!(!text.error_output().contains(TOKEN));
}

#[laravel::test(app = no_debug_app)]
async fn debug_mode_off_gets_no_debug_warning(app: Application) {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["doctor"]).await;

    assert_eq!(check(&json, "app_debug")["status"], "ok");
    assert_eq!(check(&json, "app_debug")["message"], "APP_DEBUG is false.");
}

#[laravel::test]
async fn an_environment_that_is_not_production_and_debug_mode_warn(app: Application) {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let environment = check(&json, "app_env");
    let debug = check(&json, "app_debug");

    assert_eq!(environment["status"], "warn");
    assert!(environment["message"].as_str().unwrap().contains("APP_ENV is testing"));
    assert!(environment["fix"].as_str().unwrap().contains("APP_ENV=production"));
    assert_eq!(debug["status"], "warn");
    assert!(debug["message"].as_str().unwrap().contains("APP_DEBUG is true"));
    let errors = json["errors"].as_array().unwrap();
    assert!(!errors.iter().any(|error| error["code"].as_str().unwrap() == "app_env"));
}

#[laravel::test]
async fn the_doctor_text_has_a_fix_line_for_each_problem(app: Application) {
    let _http = healthy();

    let result = app.command("doctor").await;
    let output = result.output();

    assert!(output.contains("owner"));
    assert!(output.contains("Fix: "));
    assert!(output.contains(" ok, ") && output.contains(" warn, ") && output.contains(" fail."));
    assert!(output.contains(app::services::mcp_connect::V020_CONFIG_NOTE));
    // The mail fix names the button of the app, not the MCP admin tool.
    assert!(output.contains("click \"Send a test\" on an email channel"), "{output}");
    assert!(!output.contains("send-test-email"), "{output}");
}

#[laravel::test]
async fn fix_with_json_writes_one_json_object(app: Application) {
    let _http = healthy();

    let (code, json, _) = run_json(&app, &["doctor", "--fix"]).await;

    assert!(code <= 1);
    assert!(json["data"]["checks"].is_array());
}

/// v0.3.1 removed the `rustybar:` prefix of the commands, with no alias. Each old name gets the
/// unknown command error of the framework, a non-zero exit code and no stdout. The test builds
/// each old name from the prefix, so the repo holds the old names only in the changelog.
#[laravel::test]
async fn an_old_command_name_is_unknown(app: Application) {
    let prefix = ["rustybar", ":"].concat();

    for name in [
        "alerts:dispatch",
        "demo",
        "doctor",
        "install",
        "issues:unmute",
        "mcp:connect",
        "openapi",
        "project:create",
        "project:keys",
        "project:list",
        "prune",
        "setup-url",
        "status",
        "token:create",
        "token:list",
        "token:revoke",
        "user:list",
        "user:password",
    ] {
        let old = format!("{prefix}{name}");
        let result = app.command_args([old.as_str(), "--json"]).await;

        result.assert_failed();
        assert_eq!(result.output(), "", "{old} writes nothing to stdout");
        assert!(result.error_output().contains(&old), "{old}: {}", result.error_output());
    }
}

#[laravel::test]
async fn doctor_warns_about_requests_from_an_untrusted_private_address(app: Application) {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "trusted_proxies")["status"], "ok");
    assert_eq!(
        check(&json, "trusted_proxies")["message"],
        "The app trusts X-Forwarded-For from 127.0.0.1, ::1."
    );

    // A proxy on the host reaches the container from the gateway of the Docker network. The app
    // does not trust it, so it removes the X-Forwarded-For header.
    app.get("/login")
        .with_ip([172, 18, 0, 77])
        .header("x-forwarded-for", "203.0.113.10")
        .await;

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let proxies = check(&json, "trusted_proxies");
    assert_eq!(proxies["status"], "warn");
    assert!(
        proxies["message"].as_str().unwrap().contains("172.18.0.77"),
        "{proxies}"
    );
    assert!(
        proxies["fix"].as_str().unwrap().contains("TRUSTED_PROXIES=172.18.0.77"),
        "{proxies}"
    );

    // After one day the record is old, and the check is ok again.
    app.travel(25.hours());
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "trusted_proxies")["status"], "ok");
}

/// A request from a trusted proxy with no X-Forwarded-For, for example `curl` on the host to the
/// published port, is not a request from an untrusted address. The address and the network of
/// `TRUSTED_PROXIES` both count.
#[laravel::test(app = host_proxy_app)]
async fn doctor_does_not_warn_about_a_trusted_proxy_with_no_forwarded_client(app: Application) {
    let _http = healthy();

    for peer in [[172, 17, 0, 1], [172, 18, 0, 77]] {
        app.get("/login").with_ip(peer).await;
    }

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let proxies = check(&json, "trusted_proxies");
    assert_eq!(proxies["status"], "ok", "{proxies}");

    // Another private address is still an untrusted sender.
    app.get("/login").with_ip([172, 19, 0, 5]).await;
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let proxies = check(&json, "trusted_proxies");
    assert_eq!(proxies["status"], "warn", "{proxies}");
    assert!(proxies["message"].as_str().unwrap().contains("172.19.0.5"), "{proxies}");
}

#[laravel::test(app = any_proxy_app)]
async fn doctor_warns_about_a_star_in_trusted_proxies(app: Application) {
    let _http = healthy();

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let proxies = check(&json, "trusted_proxies");

    assert_eq!(proxies["status"], "warn");
    assert!(proxies["message"].as_str().unwrap().contains("TRUSTED_PROXIES is *"));
}

/// A database with no migrations table has run nothing, so each migration is pending.
#[laravel::test]
async fn a_database_with_no_migrations_table_has_each_migration_pending(_app: Application) -> laravel::Result<()> {
    let ran = db::table("migrations").count().await?;
    db::default_connection()?
        .query("ALTER TABLE migrations RENAME TO migrations_before")
        .statement()
        .await?;

    assert_eq!(app::services::instance_status::pending_migrations().await, Some(ran));

    Ok(())
}

/// Adds a key of the kind to the project, used `hours_ago` hours before now.
async fn legacy_key(project_id: ProjectId, kind: &str, hours_ago: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let used = utc::civil(now.checked_sub(hours_ago.hours())?);
    let created = utc::now();
    db::table("project_keys")
        .insert(values! {
            project_id: project_id,
            name: kind,
            kind: kind,
            public_key: format!("{kind}-{project_id}-{hours_ago}"),
            is_active: true,
            last_used_at: used,
            created_at: created,
            updated_at: created,
        })
        .await?;

    Ok(())
}

#[laravel::test]
async fn doctor_lists_the_projects_with_legacy_traffic(app: Application) -> laravel::Result<()> {
    // Stop the clock at a whole second. Then the stored `last_used_at` and the expected value
    // come from the same time, also when the test crosses a second boundary.
    app.freeze_second();
    let _http = healthy();
    owner().await?;
    let shop = first_project().await?;

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let legacy = check(&json, "legacy_protocols");
    assert_eq!(legacy["status"], "ok");
    assert_eq!(
        legacy["message"],
        "No project sent Sentry or Rollbar payloads in the last 7 days."
    );
    assert_eq!(legacy["projects"], json!([]));

    // A use 8 days ago does not count. A Mothtrap key never counts.
    legacy_key(shop.id, "sentry", 8 * 24).await?;
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "legacy_protocols")["status"], "ok");

    legacy_key(shop.id, "sentry", 2).await?;
    legacy_key(shop.id, "rollbar", 30).await?;
    let sentry_at = utc::iso8601(laravel::now().timestamp().checked_sub(2.hours())?);

    let (code, json, _) = run_json(&app, &["doctor"]).await;
    let legacy = check(&json, "legacy_protocols");
    assert_eq!(legacy["status"], "warn");
    assert_eq!(
        legacy["message"],
        format!(
            "1 project sent Sentry or Rollbar payloads in the last 7 days: Shop (id {}, Rollbar and Sentry, last at {sentry_at}). These SDKs are deprecated, and v1.0.0 removes them.",
            shop.id
        )
    );
    assert_eq!(
        legacy["fix"],
        "Move each app of these projects to a Mothtrap SDK. Read http://localhost/docs/migrate."
    );
    assert_eq!(
        legacy["projects"],
        json!([{
            "id": shop.id,
            "name": "Shop",
            "protocols": ["rollbar", "sentry"],
            "last_used_at": sentry_at,
        }])
    );
    // A warning does not fail the doctor.
    let errors = json["errors"].as_array().unwrap();
    assert!(!errors.iter().any(|error| error["code"] == "legacy_protocols"));
    assert!(code <= 1);
    // The other checks have no project list.
    assert!(check(&json, "app_key").get("projects").is_none());

    let text = app.command("doctor").await;
    let output = text.output();
    assert!(
        output.contains("legacy_protocols  1 project sent Sentry or Rollbar payloads"),
        "{output}"
    );
    assert!(
        output.contains("Fix: Move each app of these projects to a Mothtrap SDK."),
        "{output}"
    );

    // A deleted project does not count.
    db::table("projects")
        .filter(col("id").eq(shop.id))
        .update(values! { deleted_at: utc::now() })
        .await?;
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "legacy_protocols")["status"], "ok");

    Ok(())
}

#[laravel::test(app = old_env_names_app)]
async fn doctor_lists_the_old_variable_names(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;

    let (code, json, _) = run_json(&app, &["doctor"]).await;
    let names = check(&json, "env_names");
    assert_eq!(names["status"], "warn");
    assert_eq!(
        names["message"],
        "These variables have an old name: RUSTYBAR_API_RATE_LIMIT (use MOTHTRAP_API_RATE_LIMIT), RUSTYBAR_INGEST (use MOTHTRAP_INGEST). The old names work until v1.0.0. Rename them."
    );
    assert_eq!(
        names["env_names"],
        json!([
            {"old": "RUSTYBAR_API_RATE_LIMIT", "new": "MOTHTRAP_API_RATE_LIMIT"},
            {"old": "RUSTYBAR_INGEST", "new": "MOTHTRAP_INGEST"},
        ])
    );
    assert!(check(&json, "app_key").get("env_names").is_none());
    // The old name still works: the ingest check is off.
    assert_eq!(check(&json, "ingest")["status"], "ok");
    assert!(code <= 1);

    let text = app.command("doctor").await;
    let output = text.output();
    assert!(
        output.contains("env_names  These variables have an old name"),
        "{output}"
    );

    Ok(())
}
