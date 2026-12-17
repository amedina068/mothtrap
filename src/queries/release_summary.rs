//! The numbers of each release: the first and the last stored event, the count of stored events,
//! and the issues that the release started. Retention deletes old events, so `events` can go down.

use std::collections::HashMap;

use laravel::db;
use laravel::pagination::Paginator;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::Release;
use crate::services::{page, time_format};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ReleaseRow {
    pub id: i64,
    pub version: String,
    pub created_at: Option<String>,
    pub first_event: Option<String>,
    pub last_event: Option<String>,
    pub events: i64,
    pub new_issues: i64,
}

#[derive(db::FromRow)]
struct EventTotals {
    release: String,
    first_event: Option<Timestamp>,
    last_event: Option<Timestamp>,
    total: i64,
}

#[derive(db::FromRow)]
struct IssueTotal {
    first_release: String,
    total: i64,
}

/// The issues that each release started, by version. A version with no new issue is not in the
/// map. The REST API and the MCP `list-releases` tool read the same numbers.
pub async fn new_issue_counts(project_id: i64, versions: Vec<String>) -> laravel::Result<HashMap<String, i64>> {
    if versions.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = db::query!(
        "SELECT first_release, COUNT(*) AS total FROM issues \
         WHERE project_id = {project_id} AND first_release IN ({...versions}) GROUP BY first_release"
    )
    .select_as::<IssueTotal>()
    .await?;

    Ok(rows.into_iter().map(|row| (row.first_release, row.total)).collect())
}

/// One page of the releases of the project, newest first, `page::PER_PAGE` on a page. The page
/// number comes from the request.
pub async fn releases_page(project_id: i64) -> laravel::Result<Paginator<Release>> {
    Release::query()
        .filter(Release::project_id.eq(project_id))
        .order_by(Release::id.desc())
        .paginate(page::PER_PAGE)
        .await
}

pub async fn for_releases(project_id: i64, releases: Vec<Release>) -> laravel::Result<Vec<ReleaseRow>> {
    if releases.is_empty() {
        return Ok(Vec::new());
    }

    let versions: Vec<String> = releases.iter().map(|release| release.version.clone()).collect();

    // The (project_id, release) index of events serves this query.
    let events: HashMap<String, EventTotals> = db::query!(
        "SELECT release, MIN(received_at) AS first_event, MAX(received_at) AS last_event, COUNT(*) AS total \
         FROM events WHERE project_id = {project_id} AND release IN ({...versions}) GROUP BY release"
    )
    .select_as::<EventTotals>()
    .await?
    .into_iter()
    .map(|row| (row.release.clone(), row))
    .collect();

    let new_issues = new_issue_counts(project_id, versions).await?;

    Ok(releases
        .into_iter()
        .map(|release| {
            let totals = events.get(&release.version);

            ReleaseRow {
                id: release.id,
                created_at: time_format::iso(release.created_at),
                first_event: time_format::iso(totals.and_then(|totals| totals.first_event)),
                last_event: time_format::iso(totals.and_then(|totals| totals.last_event)),
                events: totals.map_or(0, |totals| totals.total),
                new_issues: new_issues.get(&release.version).copied().unwrap_or(0),
                version: release.version,
            }
        })
        .collect())
}
