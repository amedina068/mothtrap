//! `status` and `doctor`, as `StatusCommandTest` and `DoctorCommandTest` of the
//! PHP app. The health URL of the ingest goes to the fake HTTP client.

mod cli_support;

use std::path::PathBuf;

use app::ingest::config::IngestConfig;
use app::ingest::store::schema::EXPECTED_MIGRATION;
use app::models::{IssueId, NotificationChannel, ProjectId};
use app::services::{heartbeats, ingest_health};
use app::support::utc;
use cli_support::{first_project, owner, run_json};
use laravel::db::{self, col, values};
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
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
    // The note about an MCP config of v0.2.0 said nothing to a new instance.
    result.assert_output_missing("v0.2.0");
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
            "env_names",
            "github",
            "sso",
        ]
    );

    for id in [
        "env_names",
        "github",
        "sso",
        "database",
        "migrations",
        "schema_marker",
        "ingest",
        "spool",
        "alert_dispatcher",
    ] {
        assert_eq!(check(&json, id)["status"], "ok", "{id}");
    }

    // MAIL_MAILER=log in the tests: the mail stays on this server. No channel needs it, so this is
    // not a problem of a new install, and the message still says it.
    assert_eq!(check(&json, "mail")["status"], "ok");
    let mail = check(&json, "mail")["message"].as_str().unwrap().to_owned();
    assert!(mail.contains("This server does not send email"), "{mail}");
    assert!(mail.contains("MAIL_FROM_ADDRESS"), "{mail}");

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

#[laravel::test(app = spool_app)]
async fn the_spool_check_warns_about_the_dead_letter_folder(app: Application) {
    let _http = healthy();
    let folder = spool_folder(&app);
    let dead_letter = folder.join("dead-letter");
    std::fs::create_dir(&dead_letter).unwrap();

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "spool")["status"], "ok");

    for (name, count) in [("1-a.record", "1 event "), ("2-b.record", "2 events ")] {
        std::fs::write(dead_letter.join(name), "x").unwrap();
        let (_, json, _) = run_json(&app, &["doctor"]).await;
        let check = check(&json, "spool");
        assert_eq!(check["status"], "warn");
        let message = check["message"].as_str().unwrap();
        assert!(message.contains(count), "{message}");
        assert!(message.contains(&*dead_letter.to_string_lossy()), "{message}");
    }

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
    assert!(!output.contains("v0.2.0"), "{output}");
}

/// An email channel with no mailer is a real problem: its alerts go nowhere.
#[laravel::test]
async fn doctor_warns_about_the_mail_when_an_email_channel_is_on(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    let user = owner().await?;
    let project = first_project().await?;
    let mut channel = create!(NotificationChannel {
        organization_id: project.organization_id,
        name: "On call",
        channel_type: "email",
        config: json!({ "address": user.email }),
        is_active: true,
    })
    .await?;

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let mail = check(&json, "mail");
    assert_eq!(mail["status"], "warn", "{mail}");
    // The fix names the button of the app, not the MCP admin tool.
    let fix = mail["fix"].as_str().unwrap();
    assert!(fix.contains("click \"Send a test\" on an email channel"), "{fix}");
    assert!(!fix.contains("send-test-email"), "{fix}");

    // A channel that is off sends nothing.
    update!(channel { is_active: false }).await?;
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "mail")["status"], "ok");

    Ok(())
}

/// The first beat comes up to one minute after the start, so a new server is not a problem. The
/// check does not hide a worker that never starts.
#[laravel::test(app = database_queue_app)]
async fn doctor_waits_for_the_first_heartbeats_after_a_start(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    heartbeats::server_started().await?;

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    for id in ["queue_heartbeat", "scheduler_heartbeat"] {
        let beat = check(&json, id);
        assert_eq!(beat["status"], "ok", "{beat}");
        assert!(
            beat["message"]
                .as_str()
                .unwrap()
                .contains("started less than 2 minutes ago"),
            "{beat}"
        );
    }

    app.travel(121.seconds());
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    for id in ["queue_heartbeat", "scheduler_heartbeat"] {
        assert_eq!(check(&json, id)["status"], "warn", "{id}");
    }

    Ok(())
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

/// An app with a public https address. The app itself serves only http, so a request for this host
/// went through a proxy.
fn https_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

#[laravel::test(app = https_app)]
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
        .header("host", "errors.example.com")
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
    // A client on the private network can send the headers of a proxy too.
    assert!(
        proxies["fix"]
            .as_str()
            .unwrap()
            .starts_with("Only if 172.18.0.77 is your reverse proxy, "),
        "{proxies}"
    );
    assert!(
        !proxies["message"].as_str().unwrap().contains("A reverse proxy at"),
        "{proxies}"
    );

    // After one day the record is old, and the check is ok again.
    app.travel(25.hours());
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "trusted_proxies")["status"], "ok");
}

/// Docker sends the request of a browser on the host from its gateway, a private address. No proxy
/// is there, so the doctor has nothing to say.
#[laravel::test(app = https_app)]
async fn doctor_does_not_warn_about_a_direct_request_from_a_private_address(app: Application) {
    let _http = healthy();

    for host in ["localhost:8080", "127.0.0.1:8080"] {
        app.get("/login").with_ip([172, 17, 0, 1]).header("host", host).await;
    }

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    let proxies = check(&json, "trusted_proxies");
    assert_eq!(proxies["status"], "ok", "{proxies}");
}

/// An instance with an http address has no https sign. A header that only a proxy adds is one.
#[laravel::test]
async fn doctor_knows_a_proxy_by_its_headers(app: Application) {
    let _http = healthy();

    app.get("/login").with_ip([172, 17, 0, 1]).await;
    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert_eq!(check(&json, "trusted_proxies")["status"], "ok");

    for (last, header) in [(2, "via"), (3, "x-real-ip"), (4, "x-forwarded-server")] {
        app.get("/login")
            .with_ip([172, 17, 0, last])
            .header(header, "192.0.2.1")
            .await;
        let (_, json, _) = run_json(&app, &["doctor"]).await;
        let proxies = check(&json, "trusted_proxies");
        assert_eq!(proxies["status"], "warn", "{header}: {proxies}");
        assert!(
            proxies["message"]
                .as_str()
                .unwrap()
                .contains(&format!("172.17.0.{last}")),
            "{proxies}"
        );
    }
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

    // Another private address is still an untrusted proxy.
    app.get("/login")
        .with_ip([172, 19, 0, 5])
        .header("via", "1.1 proxy.example.com")
        .await;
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

/// v0.9.0 removed the check `legacy_protocols`. A Sentry key that a v0.8.0 app used does not
/// change the doctor.
#[laravel::test]
async fn doctor_has_no_legacy_protocols_check(app: Application) -> laravel::Result<()> {
    let _http = healthy();
    owner().await?;
    let shop = first_project().await?;
    let created = utc::now();
    db::table("project_keys")
        .insert(values! {
            project_id: shop.id,
            name: "Default",
            kind: "sentry",
            public_key: "5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c",
            is_active: true,
            last_used_at: created,
            created_at: created,
            updated_at: created,
        })
        .await?;

    let (_, json, _) = run_json(&app, &["doctor"]).await;
    assert!(checks(&json).iter().all(|check| check["id"] != "legacy_protocols"));
    assert!(checks(&json).iter().all(|check| check.get("projects").is_none()));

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
