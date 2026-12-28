//! The health checks of `doctor` and of the `run-doctor` MCP tool, as `InstanceDoctor` in
//! the PHP app. Each check has an id, a status (`ok`, `warn` or `fail`), a message and a fix. An
//! `ok` check has no fix.
//!
//! The ids are the ids of the PHP app, so a script that reads them keeps working. v0.3.1 removed
//! the two PHP-only checks `storage_link` and `sqlite_php`.

use std::path::Path;

use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::alerts::senders::ChannelType;
use crate::config::env_names::{self as names, OldName};
use crate::config::mothtrap::Mothtrap;
use crate::config::sso::Setup;
use crate::config::trust::Trust;
use crate::ingest::dead_letter::{DEFAULT_MAX_BYTES, DeadLetter};
use crate::ingest::store::schema::EXPECTED_MIGRATION;
use crate::integrations::github::client::{self, GithubError};
use crate::integrations::github::jwt;
use crate::models::{GithubApp, GithubInstallation, NotificationChannel, User};
use crate::services::sso::discovery::{self, DiscoveryError};
use crate::services::sso::{self, Discovery};
use crate::services::{heartbeats, ingest_health, instance_status, mail_health, proxy_trust, users};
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
    "env_names",
    "github",
    "sso",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub status: &'static str,
    pub message: String,
    pub fix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<bool>,
    /// The old variable names of the `env_names` check. The other checks have no list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_names: Option<Vec<OldName>>,
    /// The state of the `github` check: `not_configured`, `ok`, `key_unreadable`, `clock_skew` or
    /// `unreachable`. The other checks have no state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<&'static str>,
}

impl Check {
    fn ok(id: &'static str, message: impl Into<String>) -> Self {
        Self {
            id,
            status: OK,
            message: message.into(),
            fix: String::new(),
            fixed: None,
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
        "mail" => mail().await,
        "owner" => owner().await,
        "app_env" => app_env(),
        "trusted_proxies" => trusted_proxies().await,
        "env_names" => env_names(),
        "github" => github().await,
        "sso" => sso_login().await,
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
    let dead_letter = DeadLetter::new(Path::new(path), DEFAULT_MAX_BYTES);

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
    } else if let count @ 1.. = dead_letter.count() {
        let events = if count == 1 {
            "1 event"
        } else {
            &format!("{count} events")
        };
        Check::warn(
            "spool",
            format!(
                "The folder {} has {events} that the ingest could not store.",
                dead_letter.dir().display()
            ),
            "Read \"The dead-letter folder\" in docs/ingest-health.md of the Mothtrap repository. It tells how to send the events again. Then delete the files.",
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

    if !heartbeats::is_fresh(beat) && heartbeats::is_starting().await {
        return Check::ok(
            "queue_heartbeat",
            "The server started less than 2 minutes ago. The first heartbeat of the queue worker is still to come.",
        );
    }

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

    if !heartbeats::is_fresh(beat) && heartbeats::is_starting().await {
        return Check::ok(
            "scheduler_heartbeat",
            "The server started less than 2 minutes ago. The first run of the scheduler is still to come.",
        );
    }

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

/// A mailer that sends nothing is a problem when a channel needs it, or when somebody chose a mailer
/// and did not finish its setup. A new install has neither.
async fn mail() -> Check {
    match mail_health::message() {
        Some(_) if !mail_health::is_incomplete() && !has_email_channel().await => Check::ok(
            "mail",
            format!(
                "This server does not send email, and no active channel needs it. For email alerts: {}",
                mail_health::SETUP
            ),
        ),
        Some(health) => Check::warn(
            "mail",
            format!(
                "{health} Invitations and password reset emails also do not leave this server. The alerts of the other channel types work."
            ),
            format!(
                "{} Then open Channels in the app, and click \"Send a test\" on an email channel.",
                mail_health::SETUP
            ),
        ),
        None => Check::ok("mail", format!("The mailer is {}.", laravel::config().mail.default)),
    }
}

/// Whether an active channel sends email. A database error reads as yes, so the check still warns.
async fn has_email_channel() -> bool {
    NotificationChannel::query()
        .filter(NotificationChannel::channel_type.eq(ChannelType::Email.as_str()))
        .filter(NotificationChannel::is_active.eq(true))
        .exists()
        .await
        .unwrap_or(true)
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

/// `TRUSTED_PROXIES=*`, or requests that look like those of a proxy on a private address that is not
/// trusted, as from a proxy on the host in front of the Compose stack. A client on the private network
/// can send the same headers, so the text never says that the address is a proxy.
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
                "Requests with the signs of a reverse proxy come from the private address {}, and the app does not trust this address (last at {}). If it is your proxy, the app sees this address for each client, so the login limit and the ingest limits are one limit for all clients.",
                record.address,
                laravel::time::Timestamp::from_second(record.at).map_or_else(|_| record.at.to_string(), iso8601)
            ),
            format!(
                "Only if {0} is your reverse proxy, set TRUSTED_PROXIES={0} and start the container again. Never use the address of a client: that client can then send a false address to the IP limits. A proxy on the host has the address of the gateway of the Docker network.",
                record.address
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

/// Reads the discovery document of the identity provider now, and not from the memory. The check
/// always shows the callback URL, because an operator copies it to the provider first.
async fn sso_login() -> Check {
    let callback = sso::callback_url();
    let issuer = match sso::setup() {
        Setup::Off => {
            return Check::ok("sso", format!("Single sign-on is off. Its callback URL is {callback}."));
        }
        Setup::Incomplete(missing) => {
            return Check::warn(
                "sso",
                format!(
                    "Single sign-on is off, because these variables have no value: {}.",
                    missing.join(", ")
                ),
                format!(
                    "Set {}. To keep single sign-on off, remove all of them. {}",
                    sso::VARIABLES.join(", "),
                    sso::APPLY_VARIABLES
                ),
            );
        }
        Setup::Refused(reason) => {
            return Check::fail(
                "sso",
                format!("Single sign-on is off. {reason}"),
                format!("Correct OIDC_ISSUER. {}", sso::APPLY_VARIABLES),
            );
        }
        Setup::On { issuer, .. } => issuer,
    };
    let url = discovery::document_url(&issuer);
    let Ok(service) = laravel::resolve::<Discovery>().await else {
        return Check::warn("sso", "The single sign-on service did not start.", "Run doctor again.");
    };

    match service.fetch(&issuer).await {
        Ok(document) if document.refuses_a_client_secret() => Check::warn(
            "sso",
            format!("The identity provider {issuer} does not list a client authentication with a client secret."),
            "Permit client_secret_basic for the client of Mothtrap at the identity provider.",
        ),
        Ok(_) => sso_members(&issuer, &callback).await,
        // The instance owner can still use the password.
        Err(error) if error.is_temporary() => Check::warn(
            "sso",
            error.to_string(),
            format!("Make sure that this server can open {url}."),
        ),
        Err(error) => {
            let fix = match error {
                DiscoveryError::OtherIssuer(_) => format!(
                    "Open {url}. Set OIDC_ISSUER to the exact value of \"issuer\" in that document. {}",
                    sso::APPLY_VARIABLES
                ),
                DiscoveryError::Unprotected(_) => {
                    format!("Correct the provider. Each URL in {url} must start with https://.")
                }
                // The path is wrong, so the document at the correct path is not known.
                _ => format!(
                    "Compare OIDC_ISSUER with the example for your provider in docs/sso.md. The issuer can need a path, for example /realms/<realm>. {}",
                    sso::APPLY_VARIABLES
                ),
            };

            Check::fail("sso", error.to_string(), fix)
        }
    }
}

/// The provider answers. A member whose email is not verified still cannot link at the first login.
async fn sso_members(issuer: &str, callback: &str) -> Check {
    let message = format!(
        "Single sign-on uses {issuer}. The callback URL is {callback}. This check does not test the client ID or the client secret. To test them, log in one time."
    );

    match users::count_without_a_link(issuer).await {
        // The check of the database shows a fault of the query.
        Ok(0) | Err(_) => Check::ok("sso", message),
        Ok(count) => {
            let members = if count == 1 {
                "1 member has an email that Mothtrap did not verify, so the first login of this member does not work."
                    .to_owned()
            } else {
                format!(
                    "{count} members have an email that Mothtrap did not verify, so the first login of these members does not work."
                )
            };

            Check::warn(
                "sso",
                format!("{message} {members}"),
                "First make sure that each account belongs to the person with its email. The name and the date in mothtrap user:list help you. Then run mothtrap user:sso <email>. If the email at the provider is another one, add --email=<address at the provider>.",
            )
        }
    }
}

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
        return state(
            Check::ok(
                "github",
                "No GitHub App is set up. The instance owner can create it on the Integrations page.",
            ),
            "not_configured",
        );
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

    // Not a problem of the server, so the check stays ok. The text names the next step.
    let not_installed = GithubInstallation::query()
        .get()
        .await
        .is_ok_and(|rows| !rows.iter().any(GithubInstallation::is_active));
    let mut message = "GitHub accepts the GitHub App, and the clock of this server is correct.".to_owned();

    if not_installed {
        message.push_str(
            " No organization installed the app yet. An admin selects Connect GitHub on the Integrations page.",
        );
    }

    state(Check::ok("github", message), "ok")
}

/// The seconds between the clock of this server and the `date` header of GitHub. Positive when
/// this server is ahead.
fn clock_skew(date: Option<&str>) -> Option<i64> {
    let github = chrono::DateTime::parse_from_rfc2822(date?.trim()).ok()?.timestamp();

    Some(laravel::now().timestamp().as_second() - github)
}
