//! The health checks of `doctor` and of the `run-doctor` MCP tool, as `InstanceDoctor` in
//! the PHP app. Each check has an id, a status (`ok`, `warn` or `fail`), a message and a fix. An
//! `ok` check has no fix.
//!
//! The ids are the ids of the PHP app, so a script that reads them keeps working. v0.3.1 removed
//! the two PHP-only checks `storage_link` and `sqlite_php`.

use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::config::env_names::{self as names, OldName};
use crate::config::mothtrap::Mothtrap;
use crate::config::trust::Trust;
use crate::ingest::http::deprecation::MIGRATE_PATH;
use crate::ingest::store::schema::EXPECTED_MIGRATION;
use crate::integrations::github::client::{self, GithubError};
use crate::integrations::github::jwt;
use crate::models::{GithubApp, KeyKind, Project, ProjectId, User};
use crate::queries::legacy_keys::{self, RECENT_DAYS};
use crate::services::{app_url, heartbeats, ingest_health, instance_status, mail_health, proxy_trust};
use crate::support::utc;
use crate::support::utc::iso8601;

pub const OK: &str = "ok";
pub const WARN: &str = "warn";
pub const FAIL: &str = "fail";

/// The checks that `--fix` can repair.
pub const SAFE_FIXES: [&str; 1] = ["spool"];

/// A signal that waits longer than this has no dispatcher.
pub const SIGNAL_STALE_MINUTES: i64 = 5;

/// The ids of the checks, in order.
pub const IDS: [&str; 19] = [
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
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub status: &'static str,
    pub message: String,
    pub fix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<bool>,
    /// The projects of the `legacy_protocols` check. The other checks have no list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<LegacyProject>>,
    /// The old variable names of the `env_names` check. The other checks have no list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_names: Option<Vec<OldName>>,
    /// The state of the `github` check: `not_configured`, `ok`, `key_unreadable`, `clock_skew` or
    /// `unreachable`. The other checks have no state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<&'static str>,
}

/// A project that sent Sentry or Rollbar payloads in the last 7 days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LegacyProject {
    pub id: ProjectId,
    pub name: String,
    /// `sentry`, `rollbar` or both, Rollbar first.
    pub protocols: Vec<KeyKind>,
    /// The last use of a legacy key of the project, in ISO 8601.
    pub last_used_at: String,
}

impl Check {
    fn ok(id: &'static str, message: impl Into<String>) -> Self {
        Self {
            id,
            status: OK,
            message: message.into(),
            fix: String::new(),
            fixed: None,
            projects: None,
            env_names: None,
            github: None,
        }
    }

    fn warn(id: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            id,
            status: WARN,
            message: message.into(),
            fix: fix.into(),
            fixed: None,
            projects: None,
            env_names: None,
            github: None,
        }
    }

    fn fail(id: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            id,
            status: FAIL,
            message: message.into(),
            fix: fix.into(),
            fixed: None,
            projects: None,
            env_names: None,
            github: None,
        }
    }
}

/// `{ok, warn, fail}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub ok: usize,
    pub warn: usize,
    pub fail: usize,
}

pub fn summary(checks: &[Check]) -> Summary {
    let count = |status: &str| checks.iter().filter(|check| check.status == status).count();

    Summary {
        ok: count(OK),
        warn: count(WARN),
        fail: count(FAIL),
    }
}

/// Runs each check. With `fix`, a safe fix runs for a check that is not ok, and the check runs
/// again.
pub async fn run(fix: bool) -> Vec<Check> {
    let mut checks = Vec::with_capacity(IDS.len());

    for id in IDS {
        let mut check = check(id).await;

        if fix && check.status != OK && SAFE_FIXES.contains(&id) {
            repair(id);
            check = self::check(id).await;
            check.fixed = Some(check.status == OK);
        }

        checks.push(check);
    }

    checks
}

async fn check(id: &'static str) -> Check {
    match id {
        "app_key" => app_key(),
        "database" => database().await,
        "migrations" => migrations().await,
        "schema_marker" => schema_marker().await,
        "storage_writable" => storage_writable(),
        "ingest" => ingest().await,
        "spool" => spool(),
        "queue_heartbeat" => queue_heartbeat().await,
        "scheduler_heartbeat" => scheduler_heartbeat().await,
        "alert_dispatcher" => alert_dispatcher().await,
        "cache_store" => cache_store(),
        "mail" => mail(),
        "owner" => owner().await,
        "app_env" => app_env(),
        "trusted_proxies" => trusted_proxies().await,
        "legacy_protocols" => legacy_protocols().await,
        "env_names" => env_names(),
        "github" => github().await,
        _ => app_debug(),
    }
}

fn repair(id: &str) {
    if id == "spool" {
        let (path, _) = ingest_health::spool_settings();
        // The check runs again after the repair and reports the result.
        let _ = std::fs::create_dir_all(path);
    }
}

fn app_key() -> Check {
    if laravel::config().app.key.as_deref().is_some_and(|key| !key.is_empty()) {
        Check::ok("app_key", "APP_KEY is set.")
    } else {
        Check::fail(
            "app_key",
            "APP_KEY is empty. Sessions, the setup token and the notification settings do not work.",
            "Set APP_KEY in the environment. In the Docker image, the key is in /data/.secrets/app_key.",
        )
    }
}

async fn database() -> Check {
    let database = instance_status::database().await;
    let driver = database["driver"].as_str().unwrap_or_default().to_owned();

    if database["connected"] == Value::Bool(true) {
        Check::ok("database", format!("The {driver} database answers."))
    } else {
        Check::fail(
            "database",
            format!(
                "The {driver} database does not answer: {}",
                database["error"].as_str().unwrap_or_default()
            ),
            "Make sure that the DB_* variables are correct and that the database server runs.",
        )
    }
}

async fn migrations() -> Check {
    match instance_status::pending_migrations().await {
        None => Check::fail(
            "migrations",
            "The migration state cannot be read.",
            "Correct the database check first.",
        ),
        Some(0) => Check::ok("migrations", "All migrations ran."),
        Some(pending) => Check::warn(
            "migrations",
            format!("{pending} migrations did not run."),
            "Run mothtrap migrate --force. The doctor does not run migrations.",
        ),
    }
}

async fn schema_marker() -> Check {
    match instance_status::schema_marker_ran().await {
        Some(true) => Check::ok(
            "schema_marker",
            format!("The ingest schema migration {EXPECTED_MIGRATION} ran."),
        ),
        Some(false) => Check::fail(
            "schema_marker",
            format!(
                "The ingest schema migration {EXPECTED_MIGRATION} did not run. The Rust ingest does not start without it."
            ),
            "Run mothtrap migrate --force. Then restart the ingest.",
        ),
        None => Check::fail(
            "schema_marker",
            "The migrations table cannot be read.",
            "Correct the database check first.",
        ),
    }
}

fn storage_writable() -> Check {
    let base = laravel::config().app.base_path.clone();
    let blocked: Vec<String> = ["storage/app", "storage/framework/cache", "storage/logs"]
        .iter()
        .map(|folder| base.join(folder))
        .filter(|path| {
            if !path.is_dir() {
                let _ = std::fs::create_dir_all(path);
            }

            !path.is_dir() || !ingest_health::is_writable(path)
        })
        .map(|path| path.to_string_lossy().into_owned())
        .collect();

    if blocked.is_empty() {
        Check::ok("storage_writable", "The storage folders are writable.")
    } else {
        Check::fail(
            "storage_writable",
            format!("These folders are missing or not writable: {}.", blocked.join(", ")),
            "Give the web server user write access to the storage folder.",
        )
    }
}

async fn ingest() -> Check {
    let health = ingest_health::check().await;
    let url = health["url"].as_str().unwrap_or_default();

    if health["enabled"] != Value::Bool(true) {
        return Check::ok(
            "ingest",
            "The ingest of this container is off (MOTHTRAP_INGEST=false). Another container runs it.",
        );
    }

    if health["reachable"] != Value::Bool(true) {
        return Check::fail(
            "ingest",
            format!(
                "The ingest does not answer at {url}: {}. The SDKs cannot send events.",
                health["error"].as_str().unwrap_or_default()
            ),
            "Start the ingest. In the Docker image, the s6 service mothtrap-web runs the ingest: read docker logs for its error. Outside Docker, run mothtrap serve, or set MOTHTRAP_INGEST_HEALTH_URL.",
        );
    }

    if health["status"] != "ok" {
        return Check::fail(
            "ingest",
            format!(
                "The ingest answers at {url}, but it is not healthy ({}). The database check of the ingest failed.",
                health["status"].as_str().unwrap_or_default()
            ),
            "Make sure that the ingest uses the same DB_* variables as Laravel. Read the log of the ingest.",
        );
    }

    let version = health["version"]
        .as_str()
        .map_or_else(|| ".".to_owned(), |version| format!(" (version {version})."));

    Check::ok("ingest", format!("The ingest answers at {url}{version}"))
}

fn spool() -> Check {
    if !ingest_health::enabled() {
        return Check::ok(
            "spool",
            "The ingest of this container is off. The other container owns the spool.",
        );
    }

    let spool = ingest_health::spool();
    let path = spool["path"].as_str().unwrap_or_default();
    let bytes = spool["bytes"].as_u64().unwrap_or_default();
    let limit = spool["limit_bytes"].as_u64().unwrap_or(1);
    let ratio = spool["used_ratio"].as_f64().unwrap_or_default();
    let used = (ratio * 100.0).round() as i64;

    if spool["exists"] != Value::Bool(true) {
        Check::warn(
            "spool",
            format!("The spool folder {path} does not exist."),
            "Run mothtrap doctor --fix, or set MOTHTRAP_SPOOL_DIR to the spool folder of the ingest.",
        )
    } else if spool["writable"] != Value::Bool(true) {
        Check::fail(
            "spool",
            format!("The spool folder {path} is not writable. The ingest cannot accept events."),
            "Give the user of the ingest write access to the spool folder.",
        )
    } else if bytes >= limit {
        Check::fail(
            "spool",
            format!("The spool holds {bytes} bytes, the limit is {limit}. The ingest refuses new events with 429."),
            "Make sure that the database answers, so that the ingest worker can empty the spool. Or set a larger MOTHTRAP_SPOOL_MAX_MB.",
        )
    } else if ratio >= ingest_health::SPOOL_WARN_RATIO {
        Check::warn(
            "spool",
            format!("The spool is {used}% full ({bytes} of {limit} bytes)."),
            "Make sure that the database is fast enough for the event rate. Read get-ingest-health for the events each minute.",
        )
    } else {
        Check::ok("spool", format!("The spool is writable and {used}% full."))
    }
}

async fn queue_heartbeat() -> Check {
    let connection = laravel::config().queue.default.clone();

    if instance_status::worker(&connection) == "none" {
        return Check::ok(
            "queue_heartbeat",
            format!("The queue is {connection}. Each job runs inside its request, so no worker is necessary."),
        );
    }

    let beat = heartbeats::last(heartbeats::QUEUE).await;

    match beat {
        Some(at) if heartbeats::is_fresh(beat) => Check::ok(
            "queue_heartbeat",
            format!("A queue worker ran a job at {}.", iso8601(at)),
        ),
        _ => Check::warn(
            "queue_heartbeat",
            beat.map_or_else(
                || "No queue worker ran the heartbeat job yet. Emails and webhooks wait in the queue.".to_owned(),
                |at| {
                    format!(
                        "The last queue heartbeat is from {}. No worker took a job since then.",
                        iso8601(at)
                    )
                },
            ),
            "Start the worker: mothtrap queue:work. The scheduler must also run, because it sends the heartbeat job.",
        ),
    }
}

async fn scheduler_heartbeat() -> Check {
    let beat = heartbeats::last(heartbeats::SCHEDULER).await;

    match beat {
        Some(at) if heartbeats::is_fresh(beat) => {
            Check::ok("scheduler_heartbeat", format!("The scheduler ran at {}.", iso8601(at)))
        }
        _ => Check::warn(
            "scheduler_heartbeat",
            beat.map_or_else(
                || "The scheduler did not run yet. The retention job does not delete old events.".to_owned(),
                |at| format!("The scheduler last ran at {}.", iso8601(at)),
            ),
            "Run mothtrap schedule:work, or add a cron entry for mothtrap schedule:run each minute.",
        ),
    }
}

async fn alert_dispatcher() -> Check {
    let now = laravel::now().timestamp();
    let before = now.checked_sub(SIGNAL_STALE_MINUTES.minutes()).unwrap_or(now);
    let waiting = db::table("issue_signals")
        .filter(col("processed_at").is_null())
        .filter(col("created_at").lt(utc::civil(before)))
        .count()
        .await;

    match waiting {
        Err(_) => Check::warn(
            "alert_dispatcher",
            "The alert signals cannot be read.",
            "Correct the database and migrations checks first.",
        ),
        Ok(0) => Check::ok(
            "alert_dispatcher",
            format!("No alert signal waits longer than {SIGNAL_STALE_MINUTES} minutes."),
        ),
        Ok(waiting) => Check::warn(
            "alert_dispatcher",
            format!(
                "{waiting} {} waited longer than {SIGNAL_STALE_MINUTES} minutes. The alert dispatcher does not run, so no alert goes out.",
                if waiting == 1 { "alert signal" } else { "alert signals" }
            ),
            "In the Docker image, the s6 service mothtrap-alerts runs the dispatcher: read docker logs, and make sure that MOTHTRAP_ALERTS is not false. Outside Docker, run mothtrap alerts:dispatch --loop as a service.",
        ),
    }
}

fn cache_store() -> Check {
    let store = laravel::config().cache.default.clone();

    if matches!(store.as_str(), "array" | "memory") {
        Check::warn(
            "cache_store",
            format!(
                "The cache store is {store}. Locks, rate limits, heartbeats and login links do not last between requests."
            ),
            "Set CACHE_STORE to database, file or redis.",
        )
    } else {
        Check::ok("cache_store", format!("The cache store is {store}."))
    }
}

fn mail() -> Check {
    match mail_health::message() {
        Some(health) => Check::warn(
            "mail",
            format!(
                "{health} Invitations and password reset emails also do not leave this server. Slack, Discord, Telegram and webhook alerts work."
            ),
            "Set MAIL_MAILER=smtp with MAIL_HOST, MAIL_PORT, MAIL_USERNAME, MAIL_PASSWORD and MAIL_FROM_ADDRESS. Then open Channels in the app, and click \"Send a test\" on an email channel.",
        ),
        None => Check::ok("mail", format!("The mailer is {}.", laravel::config().mail.default)),
    }
}

async fn owner() -> Check {
    if instance_status::database().await["connected"] != Value::Bool(true) {
        return Check::fail(
            "owner",
            "The owner cannot be read, because the database does not answer.",
            "Correct the database check first.",
        );
    }

    if User::query()
        .filter(User::is_owner.eq(true))
        .exists()
        .await
        .unwrap_or(false)
    {
        Check::ok("owner", "An owner account exists.")
    } else {
        Check::warn(
            "owner",
            "This instance has no owner yet.",
            "Run mothtrap install --name=\"Your Name\" --email=you@example.com --json, or open the setup URL.",
        )
    }
}

fn app_env() -> Check {
    let environment = laravel::config().app.env.as_str().to_owned();

    if environment == "production" {
        Check::ok("app_env", "APP_ENV is production.")
    } else {
        Check::warn(
            "app_env",
            format!(
                "APP_ENV is {environment}, not production. Laravel then uses the settings for development, for example in the logs and the error pages."
            ),
            "Set APP_ENV=production in the environment of this instance.",
        )
    }
}

fn app_debug() -> Check {
    if laravel::config().app.debug {
        Check::warn(
            "app_debug",
            "APP_DEBUG is true. An error page then shows the code, the environment variables and the secrets of this instance to each visitor.",
            "Set APP_DEBUG=false in the environment of this instance.",
        )
    } else {
        Check::ok("app_debug", "APP_DEBUG is false.")
    }
}

/// `TRUSTED_PROXIES=*`, or requests from a private address that is not a trusted proxy, as from
/// a proxy on the host in front of the Compose stack.
async fn trusted_proxies() -> Check {
    let proxies = laravel::config().section::<Trust>().proxies();

    if proxies.iter().any(|proxy| proxy == "*") {
        return Check::warn(
            "trusted_proxies",
            "TRUSTED_PROXIES is *. Each client that reaches the app port can set X-Forwarded-For, for example to 127.0.0.1. Then the IP limits and the detail of /healthz trust a false address.",
            "Set TRUSTED_PROXIES to the address of your proxy, for example 172.18.0.1. Use * only when no client can reach the app port with no proxy.",
        );
    }

    if let Some(record) = proxy_trust::recent().await {
        return Check::warn(
            "trusted_proxies",
            format!(
                "Requests came from the private address {}, which is not a trusted proxy (last at {}). If a reverse proxy sends them, the app sees that address for each client, so the login limit and the ingest limits are one limit for all clients.",
                record.address,
                laravel::time::Timestamp::from_second(record.at).map_or_else(|_| record.at.to_string(), iso8601)
            ),
            format!(
                "If {} is your reverse proxy (for a Compose stack, the gateway of its Docker network), set TRUSTED_PROXIES={} and start the container again. If it is a client on your private network, you can ignore this warning.",
                record.address, record.address
            ),
        );
    }

    let mut trusted = vec!["127.0.0.1".to_owned(), "::1".to_owned()];
    trusted.extend(proxies);

    Check::ok(
        "trusted_proxies",
        format!("The app trusts X-Forwarded-For from {}.", trusted.join(", ")),
    )
}

/// The projects that sent Sentry or Rollbar payloads in the last 7 days. v1.0.0 removes both
/// protocols. It ships only when this check was empty for 14 days on the instance of the owner.
async fn legacy_protocols() -> Check {
    let Ok(projects) = legacy_projects().await else {
        return Check::warn(
            "legacy_protocols",
            "The keys of the projects cannot be read.",
            "Correct the database and migrations checks first.",
        );
    };

    if projects.is_empty() {
        let mut check = Check::ok(
            "legacy_protocols",
            format!("No project sent Sentry or Rollbar payloads in the last {RECENT_DAYS} days."),
        );
        check.projects = Some(projects);
        return check;
    }

    let list: Vec<String> = projects
        .iter()
        .map(|project| {
            let protocols: Vec<&str> = project
                .protocols
                .iter()
                .copied()
                .map(legacy_keys::protocol_label)
                .collect();
            format!(
                "{} (id {}, {}, last at {})",
                project.name,
                project.id,
                protocols.join(" and "),
                project.last_used_at
            )
        })
        .collect();
    let count = projects.len();
    let mut check = Check::warn(
        "legacy_protocols",
        format!(
            "{count} {} sent Sentry or Rollbar payloads in the last {RECENT_DAYS} days: {}. These SDKs are deprecated, and v1.0.0 removes them.",
            if count == 1 { "project" } else { "projects" },
            list.join(", ")
        ),
        format!(
            "Move each app of these projects to a Mothtrap SDK. Read {}.",
            app_url::to(MIGRATE_PATH)
        ),
    );
    check.projects = Some(projects);
    check
}

/// The old `RUSTYBAR_*` variable names that have a value. v0.5.0 renamed them to `MOTHTRAP_*`.
/// The old names work until v1.0.0.
fn env_names() -> Check {
    let old = laravel::config().section::<Mothtrap>().old_env_names.clone();

    let mut check = match names::warning(&old) {
        None => Check::ok("env_names", "Each variable has its new MOTHTRAP_ name."),
        Some(message) => Check::warn(
            "env_names",
            message,
            "Rename each variable to its new name. Then start the container again.",
        ),
    };
    check.env_names = Some(old);
    check
}

/// The most seconds between the clock of this server and the clock of GitHub. The JWT of the
/// GitHub App starts 60 seconds in the past, so a bigger skew makes GitHub refuse it.
pub const MAX_CLOCK_SKEW_SECONDS: i64 = 30;

/// The GitHub Apps of the instance: `APP_KEY` reads the credentials, `ring` reads the private key,
/// GitHub accepts the JWT, and the clock of this server is near the clock of GitHub.
async fn github() -> Check {
    let state = |mut check: Check, state: &'static str| {
        check.github = Some(state);
        check
    };
    let Ok(apps) = GithubApp::query().order_by(GithubApp::id.asc()).get().await else {
        return state(
            Check::warn("github", "The GitHub Apps could not be read.", "Run doctor again."),
            "unreachable",
        );
    };

    if apps.is_empty() {
        return state(Check::ok("github", "No GitHub App is set up."), "not_configured");
    }

    for app in &apps {
        let host = app.host().to_owned();
        let unreadable = |message: String| {
            state(
                Check::fail(
                    "github",
                    message,
                    "Create the GitHub App again on the Integrations page. To keep old secrets readable, put the old APP_KEY in APP_PREVIOUS_KEYS.",
                ),
                "key_unreadable",
            )
        };

        let Ok(credentials) = app.read_credentials() else {
            return unreadable(format!(
                "APP_KEY cannot read the credentials of the GitHub App on {host}."
            ));
        };

        if !jwt::is_readable(&credentials.private_key) {
            return unreadable(format!(
                "The private key of the GitHub App on {host} is not a valid RSA key."
            ));
        }

        let answer = client::get_app(app).await;
        let skew = match &answer {
            Ok(response) => clock_skew(response.header("date")),
            Err(_) => None,
        };

        if let Some(seconds) = skew.filter(|seconds| seconds.abs() > MAX_CLOCK_SKEW_SECONDS) {
            return state(
                Check::fail(
                    "github",
                    format!(
                        "The clock of this server is {} seconds away from the clock of GitHub. GitHub refuses the JWT of the GitHub App.",
                        seconds.abs()
                    ),
                    "Turn on time sync (NTP) on this server.",
                ),
                "clock_skew",
            );
        }

        match answer {
            Ok(_) => {}
            Err(GithubError::Unauthorized) => {
                return unreadable(format!("GitHub refused the private key of the GitHub App on {host}."));
            }
            Err(error) => {
                return state(
                    Check::warn(
                        "github",
                        format!("Mothtrap could not reach GitHub on {host}: {error}"),
                        "Check that this server can open HTTPS connections to the GitHub host.",
                    ),
                    "unreachable",
                );
            }
        }
    }

    state(
        Check::ok(
            "github",
            "GitHub accepts the GitHub App, and the clock of this server is correct.",
        ),
        "ok",
    )
}

/// The seconds between the clock of this server and the `date` header of GitHub. Positive when
/// this server is ahead.
fn clock_skew(date: Option<&str>) -> Option<i64> {
    let github = chrono::DateTime::parse_from_rfc2822(date?.trim()).ok()?.timestamp();

    Some(laravel::now().timestamp().as_second() - github)
}

async fn legacy_projects() -> laravel::Result<Vec<LegacyProject>> {
    let uses = legacy_keys::recent(None).await?;
    if uses.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<ProjectId> = uses.iter().map(|row| row.project_id).collect();
    let projects = Project::query().filter(Project::id.is_in(ids)).get().await?;

    let mut list: Vec<LegacyProject> = Vec::new();
    for row in uses {
        if let Some(last) = list.last_mut()
            && last.id == row.project_id
        {
            last.protocols.push(row.protocol);
            let at = iso8601(row.last_used_at);
            if at > last.last_used_at {
                last.last_used_at = at;
            }
            continue;
        }
        let name = projects
            .iter()
            .find(|project| project.id == row.project_id)
            .map_or_else(|| row.project_id.to_string(), |project| project.name.clone());
        list.push(LegacyProject {
            id: row.project_id,
            name,
            protocols: vec![row.protocol],
            last_used_at: iso8601(row.last_used_at),
        });
    }

    Ok(list)
}
