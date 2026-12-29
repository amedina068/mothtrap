//! The numbers of each release: the first and the last stored event, the count of stored events,
//! and the issues that the release started. Retention deletes old events, so `events` can go down.

use std::collections::HashMap;

use laravel::cache;
use laravel::db;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::{IssueId, ProjectId, Release};
use crate::services::{page, short_ids};
use crate::support::utc;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseRow {
    pub id: i64,
    pub version: String,
    pub created_at: Option<String>,
    pub first_event: Option<String>,
    pub last_event: Option<String>,
    pub events: i64,
    pub new_issues: i64,
    /// The newest deploy of the release, or `None` when the release has no deploy.
    pub last_deploy: Option<LastDeploy>,
}

/// The environment and the time of the newest deploy of a release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LastDeploy {
    pub environment: String,
    pub deployed_at: String,
}

#[derive(db::FromRow)]
struct DeployTime {
    release_id: i64,
    environment: String,
    deployed_at: Timestamp,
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
pub async fn new_issue_counts(project_id: ProjectId, versions: Vec<String>) -> laravel::Result<HashMap<String, i64>> {
    if versions.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = db::query!(
        "SELECT first_release, COUNT(*) AS total FROM issues \
         WHERE project_id = {project_id} AND first_release IN ({...versions}) AND deleted_at IS NULL \
         GROUP BY first_release"
    )
    .select_as::<IssueTotal>()
    .await?;

    Ok(rows.into_iter().map(|row| (row.first_release, row.total)).collect())
}

/// The most new issues that the page of a release lists.
const NEW_ISSUES: i64 = 5;

/// One issue that the release started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewIssue {
    pub id: IssueId,
    pub short_id: String,
    pub title: String,
    pub culprit: Option<String>,
    pub level: String,
    pub status: String,
    pub is_regression: bool,
    pub times_seen: i64,
    pub last_seen: String,
}

#[derive(db::FromRow)]
struct NewIssueRow {
    id: IssueId,
    title: String,
    culprit: Option<String>,
    level: String,
    status: String,
    is_regression: bool,
    times_seen: i64,
    last_seen: Timestamp,
}

/// The numbers and the new issues of one release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseFacts {
    pub events: i64,
    pub new_issues: i64,
    pub last_event: Option<String>,
    /// The new issues with the most events, `NEW_ISSUES` at most.
    pub first_new_issues: Vec<NewIssue>,
}

/// The numbers and the new issues of one release. They stay in the cache for `SUMMARY_TTL`
/// seconds.
///
/// No index of `issues` has `first_release`, so `new_issue_counts` reads each issue of the project.
/// `issue_releases` also has the first release of each issue, and its index starts with the project
/// and the release. So these queries read only the issues of the release.
pub async fn for_release(project_id: ProjectId, release_id: i64, version: String) -> laravel::Result<ReleaseFacts> {
    let key = format!("project:{project_id}:release-facts:{release_id}");

    cache::remember(&key, SUMMARY_TTL.seconds(), async move || {
        let events = event_totals(project_id, vec![version.clone()]).await?.remove(&version);
        let new_issues = db::query!(
            "SELECT COUNT(*) FROM issue_releases JOIN issues ON issues.id = issue_releases.issue_id \
             WHERE issue_releases.project_id = {project_id} AND issue_releases.\"release\" = {version} \
                 AND issues.first_release = issue_releases.\"release\" AND issues.deleted_at IS NULL"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let rows = db::query!(
            "SELECT issues.id, issues.title, issues.culprit, issues.level, issues.status, \
                 issues.is_regression, issues.times_seen, issues.last_seen \
             FROM issue_releases JOIN issues ON issues.id = issue_releases.issue_id \
             WHERE issue_releases.project_id = {project_id} AND issue_releases.\"release\" = {version} \
                 AND issues.first_release = issue_releases.\"release\" AND issues.deleted_at IS NULL \
             ORDER BY issues.times_seen DESC, issues.id DESC LIMIT {NEW_ISSUES}"
        )
        .select_as::<NewIssueRow>()
        .await?;

        Ok(ReleaseFacts {
            events: events.as_ref().map_or(0, |row| row.total),
            new_issues,
            last_event: events.and_then(|row| row.last_event).map(utc::iso),
            first_new_issues: rows
                .into_iter()
                .map(|row| NewIssue {
                    id: row.id,
                    short_id: short_ids::format(row.id),
                    title: row.title,
                    culprit: row.culprit,
                    level: row.level,
                    status: row.status,
                    is_regression: row.is_regression,
                    times_seen: row.times_seen,
                    last_seen: utc::iso(row.last_seen),
                })
                .collect(),
        })
    })
    .await
}

/// One page of the releases of the project, newest first, `page::PER_PAGE` on a page. The page
/// number comes from the request.
pub async fn releases_page(project_id: ProjectId) -> laravel::Result<Paginator<Release>> {
    Release::query()
        .filter(Release::project_id.eq(project_id))
        .order_by(Release::id.desc())
        .paginate(page::PER_PAGE)
        .await
}

/// The seconds that the numbers of a page of releases stay in the cache. The event totals read
/// each event of the releases, and the numbers of a release change only with new events.
pub const SUMMARY_TTL: i64 = 30;

/// The numbers of each release, in the order of `releases`. The rows of one page stay in the
/// cache for `SUMMARY_TTL` seconds.
pub async fn for_releases(project_id: ProjectId, releases: Vec<Release>) -> laravel::Result<Vec<ReleaseRow>> {
    if releases.is_empty() {
        return Ok(Vec::new());
    }

    // A page has up to 100 releases, and a cache key has at most 255 characters, so the key
    // holds the hash of the ids.
    let ids: Vec<String> = releases.iter().map(|release| release.id.to_string()).collect();
    let key = format!(
        "project:{project_id}:release-summary:{}",
        hex::encode(Sha256::digest(ids.join(",").as_bytes()))
    );

    cache::remember(&key, SUMMARY_TTL.seconds(), async move || {
        summarize(project_id, releases).await
    })
    .await
}

/// The events of each release, by version. A version with no event is not in the map.
async fn event_totals(project_id: ProjectId, versions: Vec<String>) -> laravel::Result<HashMap<String, EventTotals>> {
    // The (project_id, release, received_at) index of events has each column of this query, so the
    // database does not read the event rows.
    Ok(db::query!(
        "SELECT release, MIN(received_at) AS first_event, MAX(received_at) AS last_event, COUNT(*) AS total \
         FROM events WHERE project_id = {project_id} AND release IN ({...versions}) GROUP BY release"
    )
    .select_as::<EventTotals>()
    .await?
    .into_iter()
    .map(|row| (row.release.clone(), row))
    .collect())
}

async fn summarize(project_id: ProjectId, releases: Vec<Release>) -> laravel::Result<Vec<ReleaseRow>> {
    let versions: Vec<String> = releases.iter().map(|release| release.version.clone()).collect();

    let events = event_totals(project_id, versions.clone()).await?;
    let new_issues = new_issue_counts(project_id, versions).await?;

    // The rows come newest first, so the first row of a release is its last deploy.
    let release_ids: Vec<i64> = releases.iter().map(|release| release.id).collect();
    let mut last_deploys: HashMap<i64, LastDeploy> = HashMap::new();
    for row in db::query!(
        "SELECT release_id, environment, deployed_at FROM deploys \
         WHERE project_id = {project_id} AND release_id IN ({...release_ids}) ORDER BY deployed_at DESC, id DESC"
    )
    .select_as::<DeployTime>()
    .await?
    {
        last_deploys.entry(row.release_id).or_insert_with(|| LastDeploy {
            environment: row.environment,
            deployed_at: utc::iso(row.deployed_at),
        });
    }

    Ok(releases
        .into_iter()
        .map(|release| {
            let totals = events.get(&release.version);

            ReleaseRow {
                id: release.id,
                created_at: utc::iso_opt(release.created_at),
                first_event: utc::iso_opt(totals.and_then(|totals| totals.first_event)),
                last_event: utc::iso_opt(totals.and_then(|totals| totals.last_event)),
                events: totals.map_or(0, |totals| totals.total),
                new_issues: new_issues.get(&release.version).copied().unwrap_or(0),
                last_deploy: last_deploys.remove(&release.id),
                version: release.version,
            }
        })
        .collect())
}
