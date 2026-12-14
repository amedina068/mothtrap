//! The bodies of the 16 instance-admin tools, as `app/Mcp/Admin/Tools/*Tool.php` of the PHP app.

use std::path::{Path, PathBuf};

use laravel::db::{self, FromRow, col};
use laravel::mail::{self, Mailable, Message};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use super::redact::redact;
use super::{AUDIT_LOG, error, error_with, invalid_arguments, ok, preview, user_not_found, user_or_owner};
use crate::actions::invitations;
use crate::config::rustybar::Rustybar;
use crate::console::envelope::mask_in;
use crate::console::tokens::describe_tokens;
use crate::mcp::args::{Args, Rule};
use crate::mcp::{Caller, ToolOutput};
use crate::models::{PersonalAccessToken, Project, Role};
use crate::services::api_tokens::{self, PRODUCT, iso8601};
use crate::services::{
    heartbeats, ingest_health, instance_doctor, instance_projects, instance_status, projects, users,
};

/// The default lifetime of a token from `create-api-token`.
const DEFAULT_EXPIRY_DAYS: i64 = 90;

/// The settings that `set-setting` can change, with their allowed values.
const ALLOWED: [(&str, &str); 3] = [
    ("event_retention_days", "An integer from 1 to 3650."),
    (
        "rate_limit_per_minute",
        "An integer from 1 to 1000000, or none for no project limit.",
    ),
    ("scrub_defaults", "true or false."),
];

/// The roles that `invite-user` can give.
const ROLES: [&str; 2] = ["member", "admin"];

/// The bytes at the end of a log file that `read-recent-errors` reads.
const TAIL_BYTES: u64 = 2_000_000;

pub(super) async fn run(caller: &Caller, name: &str, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    let args = Args::new(arguments);

    Ok(match name {
        "get-instance-status" => ok(&instance_status::snapshot().await),
        "run-doctor" => run_doctor().await?,
        "get-ingest-health" => ingest_health_tool().await?,
        "list-projects" => list_projects().await?,
        "create-project" => create_project(&args).await?,
        "list-users" => list_users(&args).await?,
        "invite-user" => invite_user(caller, &args, arguments).await?,
        "list-api-tokens" => list_api_tokens(&args).await?,
        "create-api-token" => create_api_token(&args, arguments).await?,
        "revoke-api-token" => revoke_api_token(&args, arguments).await?,
        "get-settings" => get_settings().await?,
        "set-setting" => set_setting(&args, arguments).await?,
        "get-queue-health" => queue_health().await?,
        "retry-failed-jobs" => retry_failed_jobs(&args, arguments).await?,
        "read-recent-errors" => read_recent_errors(&args)?,
        "send-test-email" => send_test_email(&args).await?,
        _ => error("unknown_tool", &format!("The tool {name} does not exist."), ""),
    })
}

/// Checks the arguments. The error is the tool error of the messages.
fn check(args: &Args<'_>, rules: &[(&str, &[Rule])]) -> Result<(), ToolOutput> {
    args.validate(rules).map_err(|message| invalid_arguments(&message))
}

async fn run_doctor() -> laravel::Result<ToolOutput> {
    let mut checks = instance_doctor::run(false).await;

    // A check can show a URL or an error that holds a token.
    for check in &mut checks {
        check.message = mask_in(&check.message);
        check.fix = mask_in(&check.fix);
    }

    let summary = instance_doctor::summary(&checks);

    Ok(ok(&json!({ "checks": checks, "summary": summary })))
}

async fn ingest_health_tool() -> laravel::Result<ToolOutput> {
    let last_five = instance_status::events_since(5).await?;

    Ok(ok(&json!({
        "health": ingest_health::check().await,
        "spool": ingest_health::spool(),
        "events": {
            "last_5_minutes": last_five,
            "per_minute": (last_five as f64 / 5.0 * 100.0).round() / 100.0,
            "last_hour": instance_status::events_since(60).await?,
        },
    })))
}

async fn list_projects() -> laravel::Result<ToolOutput> {
    let list = Project::query()
        .filter(Project::is_live())
        .order_by(Project::id.asc())
        .get()
        .await?;
    let mut described = Vec::with_capacity(list.len());

    for project in &list {
        described.push(projects::describe(project, None).await?);
    }

    Ok(ok(&json!({ "projects": described })))
}

async fn create_project(args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("name", &[Rule::Required, Rule::Str, Rule::Max(255)]),
            ("platform", &[Rule::Str, Rule::Max(32)]),
            ("organization", &[Rule::Str, Rule::Max(255)]),
        ],
    ) {
        return Ok(output);
    }

    let Some(organization) = projects::organization(args.str("organization")).await? else {
        return Ok(error(
            "organization_not_found",
            "The organization does not exist.",
            "Call `list-projects` to read the organization slugs, or run php artisan rustybar:install first.",
        ));
    };

    let created = instance_projects::create(
        &organization,
        args.str("name").unwrap_or_default(),
        args.str("platform"),
    )
    .await?;

    Ok(match created {
        Ok(project) => ok(&json!({ "project": projects::describe(&project, None).await? })),
        Err(message) => error(
            "invalid_project",
            &message,
            "Correct the arguments and call the tool again.",
        ),
    })
}

async fn list_users(args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("search", &[Rule::Str, Rule::Max(255)]),
            ("limit", &[Rule::Integer, Rule::Min(1), Rule::Max(500)]),
        ],
    ) {
        return Ok(output);
    }

    let limit = args.i64("limit").unwrap_or(100).max(1) as u64;
    let found = users::search(args.str("search").unwrap_or_default(), Some(limit)).await?;

    Ok(ok(&json!({ "users": users::describe(&found).await? })))
}

async fn invite_user(caller: &Caller, args: &Args<'_>, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("email", &[Rule::Required, Rule::Email, Rule::Max(255)]),
            ("organization", &[Rule::Str, Rule::Max(255)]),
            ("role", &[Rule::Str, Rule::In(&ROLES)]),
            ("send_email", &[Rule::Boolean]),
            ("confirm", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let Some(organization) = projects::organization(args.str("organization")).await? else {
        return Ok(error(
            "organization_not_found",
            "The organization does not exist.",
            "Call `list-projects` to read the organization slugs.",
        ));
    };
    let role_name = args.str("role").unwrap_or("member");
    let role = if role_name == "admin" {
        Role::Admin
    } else {
        Role::Member
    };
    let email = args.str("email").unwrap_or_default().trim().to_lowercase();
    let send_email = args.bool("send_email").unwrap_or(true);
    let organization_json = json!({ "id": organization.id, "name": organization.name, "slug": organization.slug });
    let already_member = || {
        error(
            "already_member",
            &format!("{email} is already a member of {}.", organization.name),
            "Call `list-users` to read the members. A role change stays in the dashboard.",
        )
    };

    if is_member(organization.id, &email).await? {
        return Ok(already_member());
    }

    if let Some(output) = preview(
        "invite-user",
        arguments,
        json!({
            "action": "invite",
            "email": email,
            "organization": organization_json,
            "role": role_name,
            "send_email": send_email,
        }),
    ) {
        return Ok(output);
    }

    // Over HTTP the caller is an owner. Over stdio the first owner invites.
    let inviter = match &caller.token {
        Some(token) => Some(token.user.clone()),
        None => user_or_owner(None).await?,
    };
    let created = match invitations::invite(organization.id, &email, role, inviter.map(|user| user.id)).await {
        Ok(created) => created,
        Err(failure) if failure.downcast_ref::<laravel::validation::InvalidInput>().is_some() => {
            return Ok(already_member());
        }
        Err(failure) => return Err(failure),
    };
    let (email_sent, email_error) = if send_email {
        let body = format!(
            "You are invited to the organization {} on rustybar.\n\nOpen this link to join. It works for 7 days:\n{}\n",
            organization.name, created.url
        );

        match mail::to(created.invitation.email.clone())
            .send(TextMail {
                subject: format!("Join {} on rustybar", organization.name),
                body,
            })
            .await
        {
            Ok(_) => (true, None),
            Err(failure) => {
                tracing::error!(error = %failure, "The invitation email was not sent.");

                (
                    false,
                    Some("The email was not sent. Give invite_url to the person.".to_owned()),
                )
            }
        }
    } else {
        (false, None)
    };

    Ok(ok(&json!({
        "status": if created.renewed { "renewed" } else { "created" },
        "email": created.invitation.email,
        "organization": organization_json,
        "role": role_name,
        "invite_url": created.url,
        "expires_at": iso8601(created.invitation.expires_at),
        "email_sent": email_sent,
        "email_error": email_error,
    })))
}

async fn is_member(organization_id: i64, email: &str) -> laravel::Result<bool> {
    db::table("organization_user")
        .join("users", col("users.id").eq(col("organization_user.user_id")))
        .filter(col("organization_user.organization_id").eq(organization_id))
        .filter(db::raw!("lower(users.email) = {email}"))
        .exists()
        .await
}

async fn list_api_tokens(args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(args, &[("user_email", &[Rule::Str, Rule::Max(255)])]) {
        return Ok(output);
    }

    let user_id = match args.str("user_email").filter(|email| !email.is_empty()) {
        Some(email) => match user_or_owner(Some(email)).await? {
            Some(user) => Some(user.id),
            None => return Ok(user_not_found(Some(email))),
        },
        None => None,
    };

    Ok(ok(&json!({ "tokens": describe_tokens(user_id).await? })))
}

async fn create_api_token(args: &Args<'_>, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("name", &[Rule::Required, Rule::Str, Rule::Max(255)]),
            ("user_email", &[Rule::Str, Rule::Max(255)]),
            (
                "abilities",
                &[Rule::Array, Rule::Each(&[Rule::Str, Rule::In(&PRODUCT)])],
            ),
            ("expires_in_days", &[Rule::Integer, Rule::Min(1), Rule::Max(3650)]),
            ("confirm", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let email = args.str("user_email");
    let Some(owner) = user_or_owner(email).await? else {
        return Ok(user_not_found(email));
    };
    let days = args.i64("expires_in_days").unwrap_or(DEFAULT_EXPIRY_DAYS);
    let now = laravel::now().timestamp();
    let expires_at = now.checked_add((days * 24).hours()).unwrap_or(now);
    let abilities: Vec<String> = args
        .strings("abilities")
        .unwrap_or_else(|| PRODUCT.iter().map(|ability| (*ability).to_owned()).collect());
    let name = args.str("name").unwrap_or_default();

    if let Some(output) = preview(
        "create-api-token",
        arguments,
        json!({
            "action": "create",
            "name": name,
            "user": { "id": owner.id, "email": owner.email },
            "abilities": abilities,
            "expires_at": iso8601(expires_at),
        }),
    ) {
        return Ok(output);
    }

    Ok(
        match api_tokens::create_token(&owner, name, &abilities, Some(expires_at)).await? {
            Ok(created) => {
                let mut token = serde_json::to_value(api_tokens::describe_with(&created.token, Some(&owner)))?;
                token["value"] = json!(created.plain_text);

                ok(&json!({ "token": token }))
            }
            Err(failure) => error(
                "invalid_token_request",
                &failure.0,
                "Correct the arguments and call the tool again.",
            ),
        },
    )
}

async fn revoke_api_token(args: &Args<'_>, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("token_id", &[Rule::Required, Rule::Integer]),
            ("confirm", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let token_id = args.i64("token_id").unwrap_or_default();
    let Some(token) = PersonalAccessToken::find(token_id).await? else {
        return Ok(ok(&json!({ "status": "absent", "token_id": token_id })));
    };

    if let Some(output) = preview(
        "revoke-api-token",
        arguments,
        json!({ "action": "revoke", "token": api_tokens::describe(&token).await? }),
    ) {
        return Ok(output);
    }

    api_tokens::revoke(token.id).await?;

    Ok(ok(&json!({ "status": "revoked", "token_id": token.id })))
}

fn setting_values(project: &Project) -> Value {
    json!({
        "event_retention_days": project.event_retention_days,
        "rate_limit_per_minute": project.rate_limit_per_minute,
        "scrub_defaults": project.scrub_defaults,
    })
}

async fn get_settings() -> laravel::Result<ToolOutput> {
    let config = laravel::config();
    let list = Project::query()
        .filter(Project::is_live())
        .order_by(Project::id.asc())
        .get()
        .await?;
    let (spool_path, spool_limit) = ingest_health::spool_settings();
    let allowed: Map<String, Value> = ALLOWED
        .iter()
        .map(|(key, text)| ((*key).to_owned(), json!(text)))
        .collect();

    Ok(ok(&json!({
        "allowed": allowed,
        "projects": list.iter().map(|project| json!({
            "id": project.id,
            "slug": project.slug,
            "settings": setting_values(project),
        })).collect::<Vec<_>>(),
        "read_only": {
            "app_url": config.app.url,
            "mail_driver": config.mail.default,
            "queue_connection": config.queue.default,
            "cache_store": config.cache.default,
            "database_driver": config.database.default,
            "ingest_enabled": ingest_health::enabled(),
            "ingest_health_url": ingest_health::url(),
            "spool_path": spool_path.to_string_lossy(),
            "spool_max_mb": spool_limit / 1024 / 1024,
            "mcp_admin_http_enabled": config.section::<Rustybar>().mcp_admin_enabled,
        },
    })))
}

/// A setting value from the text of the argument: `Some(value)` when it is allowed for the key.
fn parse_setting(key: &str, raw: &Value) -> Option<Value> {
    let text = match raw {
        Value::Bool(flag) => flag.to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
    .trim()
    .to_lowercase();
    let integer = |low: i64, high: i64| {
        text.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.parse::<i64>().ok())
            .flatten()
            .filter(|number| (low..=high).contains(number))
    };

    match key {
        "event_retention_days" => integer(1, 3650).map(Value::from),
        "rate_limit_per_minute" => match text.as_str() {
            "none" | "null" | "" => Some(Value::Null),
            _ => integer(1, 1_000_000).map(Value::from),
        },
        "scrub_defaults" => match text.as_str() {
            "true" | "1" => Some(Value::Bool(true)),
            "false" | "0" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => None,
    }
}

async fn set_setting(args: &Args<'_>, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("project", &[Rule::Required, Rule::Str, Rule::Max(255)]),
            ("key", &[Rule::Required, Rule::Str]),
            ("value", &[Rule::Required]),
            ("confirm", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let key = args.str("key").unwrap_or_default();
    let Some((_, allowed)) = ALLOWED.iter().find(|(name, _)| *name == key) else {
        let names: Vec<&str> = ALLOWED.iter().map(|(name, _)| *name).collect();

        return Ok(error_with(
            "setting_not_allowed",
            &format!("The setting `{key}` cannot change through this tool."),
            "Call `get-settings` to read the settings that can change.",
            Some(json!({ "allowed": names })),
        ));
    };
    let reference = args.str("project").unwrap_or_default();
    let Some(mut project) = projects::find(reference).await? else {
        return Ok(error(
            "project_not_found",
            &format!("No project has the id or slug `{reference}`."),
            "Call `list-projects` to read the projects.",
        ));
    };
    let raw = args.get("value").cloned().unwrap_or(Value::Null);
    let raw_text = match &raw {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let Some(value) = parse_setting(key, &raw) else {
        let details = (key != "scrub_defaults").then(|| json!({ "allowed": allowed }));

        return Ok(error_with(
            "invalid_setting_value",
            &format!("The value `{raw_text}` is not allowed for `{key}`."),
            allowed,
            details,
        ));
    };
    let previous = setting_values(&project)[key].clone();
    let change = json!({
        "project": { "id": project.id, "slug": project.slug },
        "key": key,
        "previous": previous,
        "value": value,
    });
    let mut preview_value = json!({ "action": "set" });
    if let Some(map) = preview_value.as_object_mut() {
        map.extend(change.as_object().cloned().unwrap_or_default());
    }

    if let Some(output) = preview("set-setting", arguments, preview_value) {
        return Ok(output);
    }

    match key {
        "event_retention_days" => {
            let days = value.as_i64().unwrap_or(90) as i16;
            update!(project {
                event_retention_days: days
            })
            .await?;
        }
        "rate_limit_per_minute" => {
            let limit = value.as_i64().map(|limit| limit as i32);
            update!(project {
                rate_limit_per_minute: limit
            })
            .await?;
        }
        _ => {
            let scrub = value.as_bool().unwrap_or(true);
            update!(project { scrub_defaults: scrub }).await?;
        }
    }

    let mut result = change;
    result["status"] = json!(if previous == value { "unchanged" } else { "changed" });

    Ok(ok(&result))
}

#[derive(FromRow)]
struct FailedJob {
    job_id: String,
    queue: String,
    payload: String,
    error: String,
    failed_at: Timestamp,
}

async fn queue_health() -> laravel::Result<ToolOutput> {
    let connection = laravel::config().queue.default.clone();
    let worker = instance_status::worker(&connection);
    let beat = heartbeats::last(heartbeats::QUEUE).await;
    let waiting = match (worker, connection.as_str()) {
        ("none", _) => json!(0),
        (_, "database") => db::table("jobs")
            .filter(col("queue").eq("default"))
            .count()
            .await
            .map_or(Value::Null, Value::from),
        _ => Value::Null,
    };
    let count = db::table("failed_jobs").count().await?;
    let newest: Vec<FailedJob> = db::table("failed_jobs")
        .select(["job_id", "queue", "payload", "error", "failed_at"])
        .order_by(col("id").desc())
        .limit(10)
        .get()
        .await?;

    Ok(ok(&json!({
        "connection": connection,
        "worker": worker,
        "heartbeat_at": beat.map(iso8601),
        "healthy": worker == "none" || heartbeats::is_fresh(beat),
        "waiting": { "default": waiting },
        "failed": {
            "count": count,
            "newest": newest.iter().map(|job| {
                let payload: Value = serde_json::from_str(&job.payload).unwrap_or(Value::Null);
                let name = payload["display_name"].as_str().or_else(|| payload["job"].as_str());

                json!({
                    "uuid": job.job_id,
                    "queue": job.queue,
                    "job": name,
                    "failed_at": iso8601(job.failed_at),
                    "error": redact(job.error.lines().next().unwrap_or_default()),
                })
            }).collect::<Vec<_>>(),
        },
    })))
}

async fn retry_failed_jobs(args: &Args<'_>, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            (
                "uuids",
                &[Rule::Array, Rule::Max(100), Rule::Each(&[Rule::Str, Rule::Max(64)])],
            ),
            ("all", &[Rule::Boolean]),
            ("confirm", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let all = args.bool("all").unwrap_or(false);
    let mut uuids = args.strings("uuids").unwrap_or_default();
    uuids.dedup();

    if !all && uuids.is_empty() {
        return Ok(error(
            "nothing_selected",
            "Give `uuids` or `all: true`.",
            "Call `get-queue-health` to read the uuids of the failed jobs.",
        ));
    }

    let mut query = db::table("failed_jobs");

    if !all {
        query = query.filter(col("job_id").is_in(uuids));
    }

    let found: Vec<String> = query.pluck::<String>("job_id").await?;

    if found.is_empty() {
        return Ok(ok(&json!({ "status": "nothing_to_retry", "retried": [] })));
    }

    if let Some(output) = preview(
        "retry-failed-jobs",
        arguments,
        json!({ "action": "retry", "count": found.len(), "uuids": found.iter().take(100).collect::<Vec<_>>() }),
    ) {
        return Ok(output);
    }

    // The framework retries failed jobs only through its `queue:retry` command, so the tool runs
    // the command of this binary.
    let ids: Vec<String> = if all { vec!["all".to_owned()] } else { found.clone() };
    let status = tokio::process::Command::new(std::env::current_exe()?)
        .arg("queue:retry")
        .args(&ids)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await?;

    if !status.success() {
        return Ok(error(
            "retry_failed",
            "The queue:retry command did not retry each job.",
            "Run php artisan queue:retry on the server and read its output.",
        ));
    }

    Ok(ok(&json!({ "status": "retried", "retried": found })))
}

fn read_recent_errors(args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(
        args,
        &[
            ("limit", &[Rule::Integer, Rule::Min(1), Rule::Max(100)]),
            ("include_warnings", &[Rule::Boolean]),
        ],
    ) {
        return Ok(output);
    }

    let Some(file) = newest_log() else {
        return Ok(ok(&json!({
            "file": null,
            "entries": [],
            "log_channel": std::env::var("LOG_CHANNEL").unwrap_or_else(|_| "stderr".to_owned()),
        })));
    };

    let mut levels = vec!["ERROR", "CRITICAL", "ALERT", "EMERGENCY"];

    if args.bool("include_warnings").unwrap_or(false) {
        levels.push("WARNING");
    }

    let limit = args.i64("limit").unwrap_or(20).max(1) as usize;
    let entries: Vec<Value> = log_entries(&tail(&file)?)
        .into_iter()
        .filter(|entry| levels.contains(&entry.level.as_str()))
        .rev()
        .take(limit)
        .map(|entry| {
            json!({
                "time": entry.time,
                "level": entry.level,
                "message": redact(&entry.message),
                "context": redact(&entry.context),
            })
        })
        .collect();

    Ok(ok(&json!({
        "file": file.file_name().map(|name| name.to_string_lossy().into_owned()),
        "entries": entries,
    })))
}

/// The newest `*.log` file of `storage/logs` that is not the audit log.
fn newest_log() -> Option<PathBuf> {
    let folder = laravel::config().app.base_path.join("storage/logs");

    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();

            name.ends_with(".log") && !name.starts_with(AUDIT_LOG)
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

fn tail(file: &Path) -> laravel::Result<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};

    let mut handle = std::fs::File::open(file)?;
    let size = handle.metadata()?.len();
    handle.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))?;

    let mut bytes = Vec::new();
    handle.read_to_end(&mut bytes)?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

struct LogEntry {
    time: String,
    level: String,
    message: String,
    context: String,
}

/// The entries of a log: the lines of the PHP format (`[time] env.LEVEL: message`, with the
/// lines after it as the context), and the JSON lines of the Rust app.
fn log_entries(content: &str) -> Vec<LogEntry> {
    let mut entries: Vec<LogEntry> = Vec::new();
    let mut context: Vec<&str> = Vec::new();

    let flush = |entries: &mut Vec<LogEntry>, context: &mut Vec<&str>| {
        if let Some(last) = entries.last_mut()
            && last.context.is_empty()
        {
            last.context = context.iter().take(8).copied().collect::<Vec<_>>().join("\n");
        }
        context.clear();
    };

    for line in content.lines() {
        if let Some(entry) = json_entry(line).or_else(|| php_entry(line)) {
            flush(&mut entries, &mut context);
            entries.push(entry);
        } else if !entries.is_empty() {
            context.push(line);
        }
    }

    flush(&mut entries, &mut context);

    entries
}

fn php_entry(line: &str) -> Option<LogEntry> {
    let rest = line.strip_prefix('[')?;
    let (time, rest) = rest.split_once("] ")?;

    if time.len() < 19 || !time.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }

    let (channel_level, message) = rest.split_once(": ")?;
    let (_, level) = channel_level.rsplit_once('.')?;

    if level.is_empty() || !level.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }

    Some(LogEntry {
        time: time.to_owned(),
        level: level.to_owned(),
        message: message.chars().take(1000).collect(),
        context: String::new(),
    })
}

fn json_entry(line: &str) -> Option<LogEntry> {
    let Value::Object(mut entry) = serde_json::from_str::<Value>(line.trim()).ok()? else {
        return None;
    };
    let time = entry.remove("time")?.as_str()?.to_owned();
    let level = entry.remove("level")?.as_str()?.to_uppercase();
    let message = entry
        .remove("message")
        .and_then(|message| message.as_str().map(str::to_owned))
        .unwrap_or_default();
    entry.remove("target");

    Some(LogEntry {
        time,
        level: if level == "WARN" { "WARNING".to_owned() } else { level },
        message: message.chars().take(1000).collect(),
        context: if entry.is_empty() {
            String::new()
        } else {
            Value::Object(entry).to_string()
        },
    })
}

async fn send_test_email(args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = check(args, &[("to", &[Rule::Email, Rule::Max(255)])]) {
        return Ok(output);
    }

    let to = match args.str("to") {
        Some(to) => to.to_owned(),
        None => match user_or_owner(None).await? {
            Some(owner) => owner.email,
            None => return Ok(user_not_found(None)),
        },
    };
    let config = laravel::config();
    let mailer = config.mail.default.clone();
    let sent = mail::to(to.clone())
        .send(TextMail {
            subject: "rustybar test email".to_owned(),
            body: format!(
                "This is a test email from rustybar at {}. The mailer of this instance works.",
                config.app.url
            ),
        })
        .await;

    if let Err(failure) = sent {
        let first_line = failure.to_string().lines().next().unwrap_or_default().to_owned();

        return Ok(error_with(
            "mail_send_failed",
            &format!("The mailer did not send the email: {}", redact(&first_line)),
            "Make sure that MAIL_HOST, MAIL_PORT, MAIL_USERNAME, MAIL_PASSWORD and MAIL_FROM_ADDRESS are correct. Then call this tool again.",
            Some(json!({ "to": to, "mailer": mailer })),
        ));
    }

    let note = matches!(mailer.as_str(), "log" | "array").then(|| {
        format!(
            "The mailer is {mailer}, so the email did not leave this server. Set MAIL_MAILER=smtp with the MAIL_* variables to send real email."
        )
    });

    Ok(ok(&json!({
        "sent": true,
        "to": to,
        "from": config.mail.from.email(),
        "mailer": mailer,
        "note": note,
    })))
}

/// A plain-text email with a subject.
pub struct TextMail {
    pub subject: String,
    pub body: String,
}

impl Mailable for TextMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(&self.subject).text(&self.body))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{log_entries, parse_setting};

    #[test]
    fn a_setting_value_is_checked() {
        assert_eq!(parse_setting("event_retention_days", &json!("30")), Some(json!(30)));
        assert_eq!(parse_setting("event_retention_days", &json!("0")), None);
        assert_eq!(
            parse_setting("rate_limit_per_minute", &json!("none")),
            Some(json!(null))
        );
        assert_eq!(parse_setting("scrub_defaults", &json!(false)), Some(json!(false)));
        assert_eq!(parse_setting("scrub_defaults", &json!("maybe")), None);
    }

    #[test]
    fn both_log_formats_are_read() {
        let entries = log_entries(
            "[2026-12-14 10:00:00] testing.ERROR: Webhook failed\n#0 trace\n{\"time\":\"2026-12-14T10:00:01Z\",\"level\":\"warn\",\"message\":\"Slow\",\"target\":\"app\"}\n",
        );

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].level, "ERROR");
        assert_eq!(entries[0].context, "#0 trace");
        assert_eq!(entries[1].level, "WARNING");
    }
}
