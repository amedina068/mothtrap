//! The notice of the project pages when the project still sends Sentry or Rollbar payloads.
//!
//! The notice shows when a legacy key of the project has `last_used_at` in the last
//! `legacy_keys::RECENT_DAYS` days. A member can hide it for `HIDE_DAYS` days. The hide is for
//! one user and one project. It lives in the app cache (`CACHE_STORE`), so it needs no table: the
//! cache entry holds the end of the hide in seconds since the Unix epoch.

use laravel::cache;
use laravel::prelude::*;
use serde::Serialize;

use crate::ingest::http::deprecation::MIGRATE_PATH;
use crate::models::{KeyKind, Project, ProjectId, UserId};
use crate::queries::legacy_keys;
use crate::services::{app_url, project_access};
use crate::support::utc;

/// The days that a hide lasts.
pub const HIDE_DAYS: i64 = 7;

/// The props of the notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub project_id: ProjectId,
    /// One row for each legacy protocol that the project used, Rollbar before Sentry.
    pub protocols: Vec<ProtocolUse>,
    /// The page with the migration guides.
    pub migrate_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProtocolUse {
    /// `sentry` or `rollbar`.
    pub protocol: KeyKind,
    /// `Sentry` or `Rollbar`.
    pub label: &'static str,
    /// The last use, in the page format.
    pub last_used_at: String,
}

/// The notice of the project for the user, or `None`: no recent legacy use, a hide that did not
/// end, or a project that the user cannot see.
pub async fn for_user(user_id: UserId, project_id: ProjectId) -> laravel::Result<Option<Notice>> {
    let Some(project) = Project::find(project_id).await? else {
        return Ok(None);
    };
    if project.deleted_at.is_some() || project_access::role_in(user_id, &project).await?.is_none() {
        return Ok(None);
    }
    if is_hidden(user_id, project_id).await {
        return Ok(None);
    }

    let uses = legacy_keys::recent(Some(vec![project_id])).await?;
    if uses.is_empty() {
        return Ok(None);
    }

    Ok(Some(Notice {
        project_id,
        protocols: uses
            .iter()
            .map(|row| ProtocolUse {
                protocol: row.protocol,
                label: row.label(),
                last_used_at: utc::iso(row.last_used_at),
            })
            .collect(),
        migrate_url: app_url::to(MIGRATE_PATH),
    }))
}

/// Hides the notice of the project for the user for `HIDE_DAYS` days.
pub async fn hide(user_id: UserId, project_id: ProjectId) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    // A `Timestamp` takes no calendar units, so the span is in hours.
    let until = now.checked_add((HIDE_DAYS * 24).hours())?;
    cache::put(
        &cache_key(user_id, project_id),
        until.as_second().to_string(),
        HIDE_DAYS.days(),
    )
    .await?;

    Ok(())
}

/// True while a hide of the user lasts. A cache error reads as no hide, so the notice shows.
async fn is_hidden(user_id: UserId, project_id: ProjectId) -> bool {
    let value: Option<String> = cache::get(&cache_key(user_id, project_id)).await.ok().flatten();
    let until = value.and_then(|value| value.parse::<i64>().ok());

    until.is_some_and(|until| laravel::now().timestamp().as_second() < until)
}

fn cache_key(user_id: UserId, project_id: ProjectId) -> String {
    format!("mothtrap:legacy-notice:hidden:{user_id}:{project_id}")
}
