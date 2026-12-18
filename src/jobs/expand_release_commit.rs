//! Turns the short SHA in a release name into the full SHA, with the GitHub App. The job writes
//! the full SHA to `releases.commit_sha` with `commit_source = 'release_name'`.
//! `services::release_commits::for_release` then prefers the stored SHA.

use std::time::Duration;

use laravel::cache;
use laravel::db::{self, col};
use laravel::model::update;
use laravel::queue::{Attempt, Queueable, job};

use crate::integrations::github::client::{self, GithubError};
use crate::integrations::github::linked;
use crate::integrations::github::tokens::{self, Scope};
use crate::models::{ProjectId, Release};
use crate::services::release_commits::sha_in_name;
use crate::support::utc;

#[derive(Queueable)]
pub struct ExpandReleaseCommit {
    pub release_id: i64,
}

/// Three tries. A rate limit releases the job until the reset of GitHub.
#[job(
    name = "mothtrap.github.expand-release-commit",
    tries = 3,
    backoff = [60.seconds(), 300.seconds(), 900.seconds()],
    timeout = 60.seconds(),
)]
impl ExpandReleaseCommit {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let Some(mut release) = Release::find(self.release_id).await? else {
            return Ok(());
        };

        if release.commit_sha.is_some() {
            return Ok(());
        }

        let Some(short) = sha_in_name(&release.version).filter(|sha| sha.len() < 40) else {
            return Ok(());
        };
        let Some(linked) = linked::for_project(release.project_id).await? else {
            return Ok(());
        };

        let (app, link, sha) = (&linked.app, &linked.link, short.as_str());
        let result = tokens::with_token(
            app,
            &linked.installation,
            &Scope::contents_read(linked.repository_id),
            |token| async move { client::commit_sha(app, &token, &link.owner, &link.name, sha).await },
        )
        .await;

        match result {
            Ok(full) if full.len() == 40 && full.starts_with(&short) => {
                update!(release {
                    commit_sha: Some(full.to_ascii_lowercase()),
                    commit_source: Some("release_name".to_owned()),
                })
                .await?;

                Ok(())
            }
            // GitHub knows no such commit, or the SHA is not unique. A retry gives the same answer.
            Ok(_) | Err(GithubError::NotFound | GithubError::Unprocessable) => Ok(()),
            Err(GithubError::RateLimited { reset_at }) => {
                let now = laravel::now().timestamp().as_second();
                let wait = reset_at.map_or(60, |reset| (reset - now).clamp(1, 3600));
                attempt.release(Duration::from_secs(wait.unsigned_abs()));

                Ok(())
            }
            Err(error) => Err(laravel::Error::from(error)),
        }
    }
}

/// How long a release waits before the scan queues it again.
const QUEUED_FOR_HOURS: i64 = 24;

/// Queues one job for each release of the last day that has a short SHA in its name, no stored
/// commit, and a project with a linked repository. The schedule runs it every 5 minutes. A release
/// gets at most one job each day.
pub async fn queue_recent() -> laravel::Result<usize> {
    let since = utc::civil(laravel::now().timestamp() - jiff_hours(QUEUED_FOR_HOURS));
    let project_ids: Vec<ProjectId> = db::table("project_repositories")
        .select(["project_id"])
        .filter(col("github_repository_id").is_not_null())
        .filter(col("github_installation_id").is_not_null())
        .filter(col("access_lost_at").is_null())
        .pluck("project_id")
        .await?;

    if project_ids.is_empty() {
        return Ok(0);
    }

    let releases = Release::query()
        .filter(Release::project_id.is_in(project_ids) & Release::commit_sha.is_null())
        .filter(col("created_at").ge(since))
        .order_by(Release::id.asc())
        .limit(500)
        .get()
        .await?;

    queue(releases).await
}

/// Queues the newest 20 releases of a project that has a short SHA in the name and no stored
/// commit. The save of a linked repository calls it.
pub async fn queue_for_project(project_id: ProjectId) -> laravel::Result<usize> {
    let releases = Release::query()
        .filter(Release::project_id.eq(project_id) & Release::commit_sha.is_null())
        .order_by(Release::id.desc())
        .limit(20)
        .get()
        .await?;

    queue(releases).await
}

async fn queue(releases: Vec<Release>) -> laravel::Result<usize> {
    let mut queued = 0;

    for release in releases {
        if sha_in_name(&release.version).is_none_or(|sha| sha.len() == 40) {
            continue;
        }

        let key = format!("mothtrap:github:expand-release:{}", release.id);

        if cache::add(&key, true, Duration::from_secs(QUEUED_FOR_HOURS.unsigned_abs() * 3600)).await? {
            ExpandReleaseCommit { release_id: release.id }.dispatch().await?;
            queued += 1;
        }
    }

    Ok(queued)
}

fn jiff_hours(hours: i64) -> laravel::time::SignedDuration {
    laravel::time::SignedDuration::from_hours(hours)
}
