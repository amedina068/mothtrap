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

use crate::models::{ProjectId, Release};
use crate::services::page;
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

async fn summarize(project_id: ProjectId, releases: Vec<Release>) -> laravel::Result<Vec<ReleaseRow>> {
    let versions: Vec<String> = releases.iter().map(|release| release.version.clone()).collect();

    // The (project_id, release, received_at) index of events has each column of this query, so the
    // database does not read the event rows.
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
