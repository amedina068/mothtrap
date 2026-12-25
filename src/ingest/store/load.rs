//! The reads of the key cache, the stamp of the cached tables, and `last_used_at` of a key.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use laravel::db;

use crate::models::Level;
use crate::support::allowed_origins::OriginList;

use super::{connection, db_time, sql};

/// One row of `project_keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub id: i64,
    pub project_id: i64,
    /// `rustybar` for a Mothtrap key. The rows of kind `sentry` or `rollbar` of v0.8.0 and older
    /// open no route.
    pub kind: String,
    pub public_key: String,
    /// `server` or `browser` for a Mothtrap key.
    pub scope: Option<String>,
    pub is_active: bool,
    pub rate_limit_per_minute: Option<i64>,
    /// The parsed `allowed_origins` of a browser key. `None` when the key allows each origin.
    /// The cache keeps the parsed list, so the check of a request parses no JSON.
    pub allowed_origins: Option<Arc<OriginList>>,
}

/// The columns of `projects` that the ingest reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRow {
    pub id: i64,
    pub scrub_defaults: bool,
    /// The JSON text of `projects.scrub_rules`.
    pub scrub_rules: Option<String>,
    /// The JSON text of `projects.scrub_allow`.
    pub scrub_allow: Option<String>,
    pub hide_emails: bool,
    pub rate_limit_per_minute: Option<i64>,
    pub issue_limit_per_minute: Option<i64>,
}

/// An active `alert_rules` row with `trigger = 'threshold'`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThresholdRule {
    pub id: i64,
    pub project_id: i64,
    pub count: i64,
    pub window_minutes: i64,
    pub environment: Option<String>,
    pub min_level: Option<Level>,
}

/// The row count and the last `updated_at` of the cached tables. When the stamp changes, the
/// ingest loads the tables again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp(pub Vec<(i64, Option<String>)>);

/// Runs `SELECT 1`.
pub async fn ping() -> laravel::Result<()> {
    db::query!("SELECT 1").select_one().await.map(|_| ())
}

pub async fn load_stamp() -> laravel::Result<Stamp> {
    let (connection, pg) = connection()?;
    let mut stamp = Vec::new();
    for template in [
        "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM project_keys",
        "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM projects",
        "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM alert_rules",
    ] {
        let row = connection
            .query(sql::query(template, pg))
            .select_one()
            .await?
            .ok_or_else(|| laravel::Error::msg("COUNT(*) returned no row"))?;
        stamp.push((row.try_get(0)?, row.try_get(1)?));
    }
    Ok(Stamp(stamp))
}

pub async fn load_keys() -> laravel::Result<Vec<KeyRow>> {
    let (connection, pg) = connection()?;
    let rows = connection
        .query(sql::query(
            "SELECT id, project_id, kind, public_key, scope, \
             CAST(is_active AS INTEGER), CAST(rate_limit_per_minute AS BIGINT), \
             CAST(allowed_origins AS TEXT) FROM project_keys",
            pg,
        ))
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(KeyRow {
                id: row.try_get(0)?,
                project_id: row.try_get(1)?,
                kind: row.try_get(2)?,
                public_key: row.try_get(3)?,
                scope: row.try_get(4)?,
                is_active: row.try_get::<i64>(5)? != 0,
                rate_limit_per_minute: row.try_get(6)?,
                allowed_origins: OriginList::from_json(row.try_get::<Option<String>>(7)?.as_deref()).map(Arc::new),
            })
        })
        .collect()
}

/// True when a row has the stored value. The unique index on `public_key` finds it.
pub async fn has_key(stored: &str) -> laravel::Result<bool> {
    let (connection, pg) = connection()?;
    let row = connection
        .query(sql::query("SELECT 1 FROM project_keys WHERE public_key = ?", pg))
        .bind(stored)
        .select_one()
        .await?;

    Ok(row.is_some())
}

pub async fn load_projects() -> laravel::Result<Vec<ProjectRow>> {
    let (connection, pg) = connection()?;
    let rows = connection
        .query(sql::query(
            "SELECT id, CAST(scrub_defaults AS INTEGER), \
             CAST(scrub_rules AS TEXT), CAST(rate_limit_per_minute AS BIGINT), \
             CAST(issue_limit_per_minute AS BIGINT), CAST(scrub_allow AS TEXT), \
             CAST(hide_emails AS INTEGER) FROM projects",
            pg,
        ))
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(ProjectRow {
                id: row.try_get(0)?,
                scrub_defaults: row.try_get::<i64>(1)? != 0,
                scrub_rules: row.try_get(2)?,
                rate_limit_per_minute: row.try_get(3)?,
                issue_limit_per_minute: row.try_get(4)?,
                scrub_allow: row.try_get(5)?,
                hide_emails: row.try_get::<i64>(6)? != 0,
            })
        })
        .collect()
}

pub async fn load_threshold_rules() -> laravel::Result<Vec<ThresholdRule>> {
    let (connection, pg) = connection()?;
    let rows = connection
        .query(sql::query(
            "SELECT id, project_id, CAST(threshold_count AS BIGINT), \
             CAST(threshold_window_minutes AS BIGINT), environment, min_level FROM alert_rules \
             WHERE \"trigger\" = 'threshold' AND CAST(is_active AS INTEGER) = 1 \
             AND threshold_count IS NOT NULL AND threshold_window_minutes IS NOT NULL",
            pg,
        ))
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(ThresholdRule {
                id: row.try_get(0)?,
                project_id: row.try_get(1)?,
                count: row.try_get(2)?,
                window_minutes: row.try_get(3)?,
                environment: row.try_get(4)?,
                min_level: row.try_get::<Option<String>>(5)?.as_deref().and_then(Level::parse),
            })
        })
        .collect()
}

/// Sets `project_keys.last_used_at`. It does not change `updated_at`, so it does not start a
/// reload of the key cache.
pub async fn touch_key(id: i64, last_used: &DateTime<Utc>) -> laravel::Result<()> {
    let (connection, pg) = connection()?;
    connection
        .query(sql::query(
            "UPDATE project_keys SET last_used_at = ?ts WHERE id = ?",
            pg,
        ))
        .bind(db_time(last_used))
        .bind(id)
        .update()
        .await?;
    Ok(())
}

/// The name of the project, or `None` for a project that does not exist.
pub async fn project_name(id: i64) -> laravel::Result<Option<String>> {
    let (connection, pg) = connection()?;
    let row = connection
        .query(sql::query("SELECT name FROM projects WHERE id = ?", pg))
        .bind(id)
        .select_one()
        .await?;
    row.map(|row| row.try_get(0)).transpose()
}
