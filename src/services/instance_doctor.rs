//! The health checks of `rustybar:doctor` and of the `run-doctor` MCP tool, as `InstanceDoctor` in
//! the PHP app. Each check has an id, a status (`ok`, `warn` or `fail`), a message and a fix. An
//! `ok` check has no fix.
//!
//! The ids are the ids of the PHP app, so a script that reads them keeps working. Two checks
//! describe the Rust app: it serves no uploaded files (`storage_link`), and it is not PHP
//! (`sqlite_php`).

use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::ingest::store::schema::EXPECTED_MIGRATION;
use crate::models::User;
use crate::services::api_tokens::iso8601;
use crate::services::{heartbeats, ingest_health, instance_status, mail_health};
use crate::support::utc;

pub const OK: &str = "ok";
pub const WARN: &str = "warn";
pub const FAIL: &str = "fail";

/// The checks that `--fix` can repair.
pub const SAFE_FIXES: [&str; 2] = ["storage_link", "spool"];

/// A signal that waits longer than this has no dispatcher.
pub const SIGNAL_STALE_MINUTES: i64 = 5;

/// The ids of the checks, in order.
pub const IDS: [&str; 17] = [
    "app_key",
    "database",
    "migrations",
    "schema_marker",
    "storage_writable",
    "storage_link",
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
    "sqlite_php",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub status: &'static str,
    pub message: String,
    pub fix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<bool>,
}

impl Check {
    fn ok(id: &'static str, message: impl Into<String>) -> Self {
        Self {
            id,
            status: OK,
            message: message.into(),
            fix: String::new(),
            fixed: None,
        }
    }

    fn warn(id: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            id,
            status: WARN,
            message: message.into(),
            fix: fix.into(),
            fixed: None,
        }
    }

    fn fail(id: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            id,
            status: FAIL,
            message: message.into(),
            fix: fix.into(),
            fixed: None,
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
        "storage_link" => Check::ok(
            "storage_link",
            "The Rust app serves no uploaded files, so it needs no public/storage link.",
        ),
        "ingest" => ingest().await,
        "spool" => spool(),
        "queue_heartbeat" => queue_heartbeat().await,
        "scheduler_heartbeat" => scheduler_heartbeat().await,
        "alert_dispatcher" => alert_dispatcher().await,
        "cache_store" => cache_store(),
        "mail" => mail(),
        "owner" => owner().await,
        "app_env" => app_env(),
        "app_debug" => app_debug(),
        _ => sqlite(),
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
            "Run php artisan migrate --force. The doctor does not run migrations.",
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
            "Run php artisan migrate --force. Then restart the ingest.",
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
            "The ingest of this container is off (RUSTYBAR_INGEST=false). Another container runs it.",
        );
    }

    if health["reachable"] != Value::Bool(true) {
        return Check::fail(
            "ingest",
            format!(
                "The ingest does not answer at {url}: {}. The SDKs cannot send events.",
                health["error"].as_str().unwrap_or_default()
            ),
            "Start the ingest. In the Docker image, s6 runs rustybar-ingest: read docker logs for its error. Outside Docker, run the rustybar-ingest binary or set RUSTYBAR_INGEST_HEALTH_URL.",
        );
    }

    if health["status"] != Value::from("ok") {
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
            "Run php artisan rustybar:doctor --fix, or set RUSTYBAR_SPOOL_DIR to the spool folder of the ingest.",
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
            "Make sure that the database answers, so that the ingest worker can empty the spool. Or set a larger RUSTYBAR_SPOOL_MAX_MB.",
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
            "Start the worker: php artisan queue:work. The scheduler must also run, because it sends the heartbeat job.",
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
            "Run php artisan schedule:work, or add a cron entry for php artisan schedule:run each minute.",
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
            "In the Docker image, the s6 service rustybar-alerts runs the dispatcher: read docker logs, and make sure that RUSTYBAR_ALERTS is not false. Outside Docker, run php artisan rustybar:alerts:dispatch --loop as a service.",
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
                "{health} Invitations and password reset emails also do not leave this server. Slack, Discord and webhook alerts work."
            ),
            "Set MAIL_MAILER=smtp with MAIL_HOST, MAIL_PORT, MAIL_USERNAME, MAIL_PASSWORD and MAIL_FROM_ADDRESS. Then call send-test-email.",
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
            "Run php artisan rustybar:install --name=\"Your Name\" --email=you@example.com --json, or open the setup URL.",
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

/// The PHP app warned about the SQLite transaction mode of PHP 8.3. The Rust app is not PHP.
fn sqlite() -> Check {
    if laravel::config().database.default != "sqlite" {
        return Check::ok("sqlite_php", "The database is not SQLite.");
    }

    Check::ok(
        "sqlite_php",
        "The app is a Rust binary, not PHP. The SQLite transaction mode of PHP 8.3 does not apply.",
    )
}
