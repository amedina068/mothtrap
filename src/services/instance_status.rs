//! The state of the instance in one fast read.
//! `status` and the `get-instance-status` MCP tool show the same snapshot.

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::{Value, json};

use crate::config::mothtrap::Mothtrap;
use crate::ingest::store::schema::EXPECTED_MIGRATION;
use crate::mcp::ADMIN_HANDLE;
use crate::models::{Project, ProjectId, User};
use crate::services::{heartbeats, ingest_health, instance_setup, mcp_connect};
use crate::support::utc;
use crate::support::utc::iso8601;

/// The command that starts the instance-admin MCP server over stdio.
pub fn admin_stdio_command() -> String {
    format!("mothtrap mcp:start {ADMIN_HANDLE}")
}

/// The snapshot. A database that does not answer gives `null` for the values that need it.
pub async fn snapshot() -> Value {
    let config = laravel::config();
    let database = database().await;
    let connected = database["connected"] == json!(true);
    let queue_beat = heartbeats::last(heartbeats::QUEUE).await;
    let scheduler_beat = heartbeats::last(heartbeats::SCHEDULER).await;
    let queue = config.queue.default.clone();
    let worker = worker(&queue);

    json!({
        "version": version(),
        "app_url": config.app.url,
        "environment": config.app.env.as_str(),
        "database": database,
        "ingest": ingest_health::check().await,
        "queue": {
            "connection": queue,
            "worker": worker,
            "heartbeat_at": queue_beat.map(iso8601),
            // The sync driver runs each job inside the request. No worker exists, so no beat is
            // necessary.
            "healthy": queue == "sync" || heartbeats::is_fresh(queue_beat),
        },
        "scheduler": {
            "last_run_at": scheduler_beat.map(iso8601),
            "healthy": heartbeats::is_fresh(scheduler_beat),
        },
        "storage": {
            // The Rust app serves no uploaded files, so it needs no `public/storage` link.
            "link": true,
            "writable": ingest_health::is_writable(&config.app.base_path.join("storage/app")),
        },
        "mail_driver": config.mail.default,
        "cache_driver": config.cache.default,
        "mcp": {
            "enabled": true,
            "url": mcp_connect::url(),
            "admin_stdio_command": admin_stdio_command(),
            "admin_http_enabled": config.section::<Mothtrap>().mcp_admin_enabled,
        },
        "owner_exists": connected && owner_exists().await.unwrap_or(false),
        "projects_count": if connected { projects_count().await.ok() } else { None },
        "events_last_hour": if connected { events_since(60).await.ok() } else { None },
        "setup_url": if connected && instance_setup::is_needed().await.unwrap_or(false) {
            instance_setup::url().ok()
        } else {
            None
        },
    })
}

/// `APP_VERSION` of the image, or the version of the crate.
pub fn version() -> String {
    laravel::config()
        .section::<Mothtrap>()
        .app_version
        .clone()
        .filter(|version| !version.trim().is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
}

/// The process that works the queue.
pub fn worker(connection: &str) -> &'static str {
    if matches!(connection, "sync" | "null") {
        "none"
    } else {
        "queue:work"
    }
}

/// `{driver, connected, pending_migrations, error}`.
pub async fn database() -> Value {
    let driver = laravel::config().database.default.clone();

    if let Err(error) = db::query!("SELECT 1").scalar::<i64>().await {
        return json!({
            "driver": driver,
            "connected": false,
            "pending_migrations": null,
            "error": error.to_string().lines().next().unwrap_or_default(),
        });
    }

    json!({
        "driver": driver,
        "connected": true,
        "pending_migrations": pending_migrations().await,
        "error": null,
    })
}

include!(concat!(env!("OUT_DIR"), "/migration_names.rs"));

/// The migrations of this build that did not run, or `None` when the state cannot be read.
pub async fn pending_migrations() -> Option<u64> {
    match pending_migration_count().await {
        Ok(count) => Some(count),
        Err(error) => {
            tracing::warn!(error = %format_args!("{error:#}"), "The migration state cannot be read.");
            None
        }
    }
}

/// The migrations of the binary that have no row in the migrations table. A database with no
/// migrations table has run nothing. A read error is an error, not a count.
async fn pending_migration_count() -> laravel::Result<u64> {
    let connection = db::default_connection()?;
    let ran: Vec<String> = if connection.schema().has_table("migrations").await? {
        db::table("migrations").pluck::<String>("migration").await?
    } else {
        Vec::new()
    };
    let pending = MIGRATION_NAMES
        .iter()
        .filter(|name| !ran.iter().any(|item| item == *name))
        .count();

    Ok(u64::try_from(pending).unwrap_or(u64::MAX))
}

/// True when the migrations table has the row that the ingest needs before it starts.
pub async fn schema_marker_ran() -> Option<bool> {
    db::table("migrations")
        .filter(col("migration").eq(EXPECTED_MIGRATION))
        .exists()
        .await
        .ok()
}

async fn owner_exists() -> laravel::Result<bool> {
    User::query().filter(User::is_owner.eq(true)).exists().await
}

async fn projects_count() -> laravel::Result<u64> {
    Project::query().filter(Project::is_live()).count().await
}

/// The events received in the last `minutes` minutes, in all the projects. An event that only counts
/// on its issue has no row in `events`, so `issue_sampled_counts` gives the count of these events.
///
/// `events` has no index on `received_at` alone. The filter on the project ids lets the
/// (`project_id`, `received_at`) index serve the count, so the count reads only the new events, not
/// the whole table.
pub async fn events_since(minutes: i64) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let since = now.checked_sub(minutes.minutes()).unwrap_or(now);
    let project_ids: Vec<ProjectId> = db::table("projects").pluck("id").await?;

    if project_ids.is_empty() {
        return Ok(0);
    }

    let since = utc::civil(since);
    let stored = events_since_query(&project_ids, since).count().await?;
    let sampled: i64 =
        db::query!("SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_sampled_counts WHERE minute >= {since}")
            .select_as::<i64>()
            .await?
            .first()
            .copied()
            .unwrap_or(0);

    Ok(stored + sampled.unsigned_abs())
}

/// The query of `events_since`. `tests/issue_search_explain.rs` checks its plan.
pub fn events_since_query(project_ids: &[ProjectId], since: civil::DateTime) -> db::Builder {
    db::table("events")
        .filter(col("project_id").is_in(project_ids))
        .filter(col("received_at").ge(since))
}
