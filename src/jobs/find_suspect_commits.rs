//! Finds the suspect commits of a new issue with the GitHub App, and saves them with the state of
//! the lookup. `integrations::github::suspects` has the algorithm. The alert dispatcher queues the
//! job for each `new_issue` signal of a project with a linked repository, and the refresh button of
//! the issue page queues it again.
//!
//! - A rate limit of GitHub releases the job until the reset. It writes no failed job.
//! - A connection error or a `5xx` answer fails the attempt. After 3 failed attempts, the `failed`
//!   hook saves the state `failed`.
//! - The state text holds a text of Mothtrap, never the body of a GitHub answer.

use std::time::Duration;

use laravel::queue::{Attempt, Queueable, job};
use laravel::str::Uuid;

use crate::integrations::github::client::GithubError;
use crate::integrations::github::linked::{self, LinkedRepository};
use crate::integrations::github::suspects::{self, Previous};
use crate::models::{Event, GithubInstallation, Issue, IssueId, ProjectId, Release};
use crate::queries::{deploys, issue_detail};
use crate::services::release_commits::{self, ReleaseCommit};
use crate::services::{code_links, suspect_commits};
use crate::support::{event_payload, utc};

#[derive(Queueable)]
pub struct FindSuspectCommits {
    pub issue_id: i64,
    /// The event of the `new_issue` signal. With no event, the job reads the latest event.
    pub event_id: Option<Uuid>,
}

/// The most releases that the job reads to find the previous release with a commit.
const PREVIOUS_RELEASES: u64 = 50;

/// Three failed attempts, 60 s, 300 s and 900 s apart. A rate limit releases the job and does not
/// count as a failed attempt.
#[job(
    name = "mothtrap.github.find-suspect-commits",
    tries = 10,
    max_errors = 3,
    backoff = [60.seconds(), 300.seconds(), 900.seconds()],
    timeout = 60.seconds(),
)]
impl FindSuspectCommits {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let Some(issue) = Issue::find_live(IssueId::new(self.issue_id)).await? else {
            return Ok(());
        };
        let Some(linked) = linked::for_project(issue.project_id).await? else {
            return no_link(&issue).await;
        };
        let Some(event) = event(&issue, self.event_id).await? else {
            return suspect_commits::save_state(issue.id, "none", Some(suspect_commits::NO_EVENT)).await;
        };
        let Some(release) = event.release.clone().filter(|release| !release.is_empty()) else {
            return suspect_commits::save_state(issue.id, "no_commit", Some(suspect_commits::NO_RELEASE)).await;
        };
        let Some(commit) = release_commits::for_release(issue.project_id, &release).await? else {
            let text = suspect_commits::no_commit(&release);
            return suspect_commits::save_state(issue.id, "no_commit", Some(&text)).await;
        };
        let payload = event_payload::decode(&event.payload).unwrap_or_default();
        let frames = suspects::frames(&payload, &linked.link);

        if frames.is_empty() {
            return suspect_commits::save_state(issue.id, "no_frames", Some(suspect_commits::NO_FRAMES)).await;
        }

        // A released attempt already took its lookup.
        if attempt.number() == 1 && !suspect_commits::take_lookup(issue.project_id).await? {
            return suspect_commits::save_state(issue.id, "skipped", Some(suspect_commits::SKIPPED)).await;
        }

        let previous = previous(issue.project_id, &release, event.environment.as_deref(), &commit).await?;
        let found = suspects::find(&linked, &frames, &commit.sha, previous.as_ref(), &release).await;

        match found {
            Ok(found) => suspect_commits::save_found(&issue, &linked.link, found).await,
            Err(GithubError::RateLimited { reset_at }) => {
                let now = laravel::now().timestamp().as_second();
                let wait = reset_at.map_or(60, |reset| (reset - now).clamp(1, 3600));
                attempt.release(Duration::from_secs(wait.unsigned_abs()));

                Ok(())
            }
            Err(GithubError::Forbidden) => {
                let text = suspect_commits::no_access(&linked.link);
                suspect_commits::save_state(issue.id, "no_access", Some(&text)).await
            }
            Err(GithubError::NotFound | GithubError::Unprocessable) => not_found(&issue, &linked, &release).await,
            Err(error) => Err(laravel::Error::from(error)),
        }
    }

    async fn failed(self, error: &laravel::Error) {
        let reason = error.downcast_ref::<GithubError>().map(ToString::to_string);
        let text = suspect_commits::failed(reason.as_deref());

        if let Err(error) = suspect_commits::save_state(IssueId::new(self.issue_id), "failed", Some(&text)).await {
            tracing::warn!(issue = self.issue_id, error = %error, "The failed suspect commit lookup was not saved.");
        }
    }
}

/// The project has no link that an active installation can read.
async fn no_link(issue: &Issue) -> laravel::Result<()> {
    match code_links::link_for(issue.project_id).await? {
        Some(link) if link.access_lost_at.is_some() || link.github_installation_id.is_some() => {
            let text = suspect_commits::no_access(&link);
            suspect_commits::save_state(issue.id, "no_access", Some(&text)).await
        }
        _ => suspect_commits::save_state(issue.id, "no_repository", None).await,
    }
}

/// GitHub did not find the commit or the repository. When the token call marked the installation
/// as removed, the app lost the access. Else the repository has no such commit.
async fn not_found(issue: &Issue, linked: &LinkedRepository, release: &str) -> laravel::Result<()> {
    let removed = GithubInstallation::find(linked.installation.id)
        .await?
        .is_none_or(|installation| !installation.is_active());

    if removed {
        let text = suspect_commits::no_access(&linked.link);
        return suspect_commits::save_state(issue.id, "no_access", Some(&text)).await;
    }

    let text = suspect_commits::no_commit(release);
    suspect_commits::save_state(issue.id, "no_commit", Some(&text)).await
}

/// The event of the signal, or the latest event of the issue.
async fn event(issue: &Issue, event_id: Option<Uuid>) -> laravel::Result<Option<Event>> {
    if let Some(event_id) = event_id
        && let Some(event) = issue_detail::event_in_project(issue.project_id, event_id).await?
        && event.issue_id == issue.id
    {
        return Ok(Some(event));
    }

    issue_detail::latest_event(issue.id).await
}

/// The commit P of the previous release (section 6.2 of the GitHub plan):
///
/// 1. The last deploy before the deploy of C in the environment of the event, with a commit other
///    than C (`queries::deploys::previous`). Its time is the deploy time.
/// 2. With no such deploy: the release with the next lower id that has a commit, and a commit
///    other than C. The order of the releases is the order in which the ingest first saw them.
async fn previous(
    project_id: ProjectId,
    version: &str,
    environment: Option<&str>,
    commit: &ReleaseCommit,
) -> laravel::Result<Option<Previous>> {
    let Some(current) = Release::query()
        .filter(Release::project_id.eq(project_id) & Release::version.eq(version))
        .first()
        .await?
    else {
        return Ok(None);
    };

    if let Some(environment) = environment.filter(|environment| !environment.is_empty())
        && let Some(deploy) = deploys::previous(project_id, environment, current.id, &commit.sha).await?
    {
        return Ok(Some(Previous {
            sha: deploy.sha,
            since: utc::iso(deploy.deployed_at),
        }));
    }

    let older = Release::query()
        .filter(Release::project_id.eq(project_id) & Release::id.lt(current.id))
        .order_by(Release::id.desc())
        .limit(PREVIOUS_RELEASES)
        .get()
        .await?;

    for release in older {
        let sha = release
            .commit_sha
            .clone()
            .filter(|sha| release_commits::is_sha(sha))
            .or_else(|| release_commits::sha_in_name(&release.version));
        let (Some(sha), Some(since)) = (sha, release.released_at.or(release.created_at)) else {
            continue;
        };

        if sha != commit.sha {
            return Ok(Some(Previous {
                sha,
                since: utc::iso(since),
            }));
        }
    }

    Ok(None)
}
