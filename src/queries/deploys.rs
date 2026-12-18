//! The deploys of a release, and the deploy before a commit in an environment. The release page,
//! the REST API, the MCP `list-deploys` tool and the suspect commit job read them. The ingest
//! worker writes the rows (`docs/ingest-v1.md`, section 12).

use std::collections::HashMap;

use laravel::db::col;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Deploy, ProjectId, ProjectRepository, Release};
use crate::services::code_links;
use crate::services::release_commits;
use crate::support::utc;

/// The most older deploys that `previous` reads to find a deploy with another commit.
const PREVIOUS_DEPLOYS: u64 = 50;

/// One deploy of a list. The pages, the REST API and the MCP tools send this shape.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeployRow {
    pub id: i64,
    /// The id of the deploy item that the SDK sent.
    pub client_id: String,
    pub release: String,
    pub environment: String,
    pub deployed_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub commit: Option<DeployCommit>,
    pub name: Option<String>,
    pub url: Option<String>,
}

/// The commit of a deploy. `url` links to the commit when the project has a repository link and
/// the deploy names no other repository.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeployCommit {
    pub sha: String,
    pub repository: Option<String>,
    pub url: Option<String>,
}

/// The release of the project with this id, or `None`.
pub async fn find_release(project_id: ProjectId, release_id: i64) -> laravel::Result<Option<Release>> {
    Release::query()
        .filter(Release::project_id.eq(project_id) & Release::id.eq(release_id))
        .first()
        .await
}

/// The rows of the deploys of one release. The repository link of the project gives the commit
/// links.
pub async fn rows(project_id: ProjectId, release: &Release, deploys: Vec<Deploy>) -> laravel::Result<Vec<DeployRow>> {
    let link = code_links::link_for(project_id).await?;

    Ok(deploys
        .into_iter()
        .map(|deploy| row(&deploy, &release.version, link.as_ref()))
        .collect())
}

fn row(deploy: &Deploy, release: &str, link: Option<&ProjectRepository>) -> DeployRow {
    let commit = deploy.commit_sha.clone().map(|sha| DeployCommit {
        url: link.and_then(|link| commit_url(link, &sha, deploy.commit_repository.as_deref())),
        repository: deploy.commit_repository.clone(),
        sha,
    });

    DeployRow {
        id: deploy.id,
        client_id: deploy.client_id.to_string(),
        release: release.to_owned(),
        environment: deploy.environment.clone(),
        deployed_at: utc::iso(deploy.deployed_at),
        started_at: utc::iso_opt(deploy.started_at),
        finished_at: utc::iso_opt(deploy.finished_at),
        commit,
        name: deploy.name.clone(),
        url: deploy.url.clone(),
    }
}

/// The link of the commit, or `None` when the deploy names another repository than the link. A
/// link to the wrong repository is worse than no link.
pub fn commit_url(link: &ProjectRepository, sha: &str, repository: Option<&str>) -> Option<String> {
    let linked = format!("{}/{}", link.owner, link.name);
    if repository.is_some_and(|repository| !repository.eq_ignore_ascii_case(&linked)) {
        return None;
    }
    code_links::commit_url(link, sha)
}

/// The deploy before the release in an environment, with another commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousDeploy {
    /// The commit of the deploy, or of its release when the deploy has no commit.
    pub sha: String,
    pub deployed_at: Timestamp,
    pub release_id: i64,
}

/// The last deploy before the newest deploy of the release in the environment, whose commit is
/// not `sha`. `None` when the release has no deploy in the environment, or when no older deploy
/// has another commit. The suspect commit job (P of section 6.2 of the GitHub plan) reads it.
pub async fn previous(
    project_id: ProjectId,
    environment: &str,
    release_id: i64,
    sha: &str,
) -> laravel::Result<Option<PreviousDeploy>> {
    let Some(current) = Deploy::query()
        .filter(
            Deploy::project_id.eq(project_id) & Deploy::environment.eq(environment) & Deploy::release_id.eq(release_id),
        )
        .order_by(Deploy::deployed_at.desc())
        .order_by(Deploy::id.desc())
        .first()
        .await?
    else {
        return Ok(None);
    };

    previous_before(&current, sha).await
}

/// The last deploy before `current` in its environment, whose commit is not `sha`. `None` when no
/// older deploy has another commit: the first deploy of the environment. The deploy scan of resolve
/// by commit (P of section 7.3 of the GitHub plan) reads it.
pub async fn previous_before(current: &Deploy, sha: &str) -> laravel::Result<Option<PreviousDeploy>> {
    let older: Vec<Deploy> = Deploy::query()
        .filter(
            Deploy::project_id.eq(current.project_id)
                & Deploy::environment.eq(current.environment.as_str())
                & Deploy::deployed_at.le(current.deployed_at),
        )
        .order_by(Deploy::deployed_at.desc())
        .order_by(Deploy::id.desc())
        .limit(PREVIOUS_DEPLOYS)
        .get()
        .await?
        .into_iter()
        // A deploy at the same second as the current deploy counts only when it came first.
        .filter(|deploy| deploy.deployed_at < current.deployed_at || deploy.id < current.id)
        .collect();

    let release_ids: Vec<i64> = older.iter().map(|deploy| deploy.release_id).collect();
    let releases: HashMap<i64, Release> = if release_ids.is_empty() {
        HashMap::new()
    } else {
        Release::query()
            .filter(col("id").is_in(release_ids))
            .get()
            .await?
            .into_iter()
            .map(|release| (release.id, release))
            .collect()
    };

    Ok(older.into_iter().find_map(|deploy| {
        let commit = deploy
            .commit_sha
            .clone()
            .filter(|sha| release_commits::is_sha(sha))
            .or_else(|| releases.get(&deploy.release_id).and_then(release_commit))?;

        (commit != sha).then_some(PreviousDeploy {
            sha: commit,
            deployed_at: deploy.deployed_at,
            release_id: deploy.release_id,
        })
    }))
}

/// The stored commit of a release, or the SHA in its name.
fn release_commit(release: &Release) -> Option<String> {
    release
        .commit_sha
        .clone()
        .filter(|sha| release_commits::is_sha(sha))
        .or_else(|| release_commits::sha_in_name(&release.version))
}
