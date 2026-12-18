//! The deploy scan of resolve by commit (`.council/github-integration/PLAN.md`, section 7.3, path
//! B). The schedule finds each new deploy with a commit C. The job finds the commit P of the last
//! deploy before it in the same environment, reads the commits between P and C with the GitHub
//! compare call, and resolves each issue of the project that a commit message names in a fix
//! reference, in the release of the deploy.
//!
//! - The ingest queues no job, so the schedule polls `deploys` and writes one
//!   `deploy_commit_scans` row for each deploy with a commit. The row is the scan state, so the
//!   ingest table `deploys` gets no new column.
//! - The deploy must name the repository of the link, or no repository.
//! - No P (the first deploy of the environment): nothing changes.
//! - A compare status of `behind` or `diverged` is a rollback or a branch change: nothing changes.
//! - The job reads at most 1,000 commits, in pages of 100.
//! - A rate limit of GitHub releases the job until the reset. It writes no failed job.
//! - The state text holds a text of Mothtrap, never the body of a GitHub answer.

use std::collections::HashSet;
use std::time::Duration;

use laravel::db::{self, col, values};
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::SignedDuration;

use crate::actions::issues::commits::{self, Outcome};
use crate::integrations::github::client::{self, COMPARE_PER_PAGE, GithubError, ListedCommit};
use crate::integrations::github::linked::{self, LinkedRepository};
use crate::integrations::github::tokens::{self, Scope};
use crate::integrations::github::{refs, suspects};
use crate::models::{CommitRef, Deploy, IssueId, ProjectId, ProjectRepository, ReferenceSource, Release, short_sha};
use crate::queries::deploys;
use crate::services::{code_links, release_commits};
use crate::support::{transaction, utc};

#[derive(Queueable)]
pub struct ScanReleaseCommits {
    pub deploy_id: i64,
}

/// The most pages of a compare: 1,000 commits.
pub const MAX_PAGES: usize = 10;

/// The most commit references that one scan applies.
pub const MAX_REFERENCES: usize = 200;

/// A deploy that the server got earlier than this is too old to scan. A first scan after an
/// upgrade thus never resolves issues with old commits.
pub const MAX_AGE_HOURS: i64 = 24;

/// The most new deploys that the schedule queues in one run.
const QUEUE_BATCH: usize = 100;

/// The schedule also reads deploys this far below the newest scanned deploy, so a deploy that
/// committed late is not lost.
const LOOKBACK_IDS: i64 = 500;

pub const NO_REPOSITORY: &str = "The project has no GitHub repository that the GitHub App can read.";
pub const NO_PREVIOUS: &str =
    "This is the first deploy with a commit in this environment. The next deploy resolves issues.";
pub const ROLLBACK: &str =
    "The commit of this deploy is not after the commit of the previous deploy. Mothtrap changed no issue.";
pub const TOO_OLD: &str = "Mothtrap got this deploy more than 24 hours ago. Mothtrap did not scan it.";
pub const TOO_LARGE: &str = "The compare of the two deploys is too large to read. Mothtrap changed no issue.";

/// Three failed attempts, 60 s, 300 s and 900 s apart. A rate limit releases the job and does not
/// count as a failed attempt.
#[job(
    name = "mothtrap.github.scan-release-commits",
    tries = 10,
    max_errors = 3,
    backoff = [60.seconds(), 300.seconds(), 900.seconds()],
    timeout = 120.seconds(),
)]
impl ScanReleaseCommits {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let Some(deploy) = Deploy::find(self.deploy_id).await? else {
            return Ok(());
        };
        let Some(head) = deploy.commit_sha.clone().filter(|sha| release_commits::is_sha(sha)) else {
            return save(&deploy, Scan::state("no_commit")).await;
        };
        let Some(linked) = linked::for_project(deploy.project_id).await? else {
            return save(&deploy, Scan::state("no_repository").detail(NO_REPOSITORY)).await;
        };
        let repository = format!("{}/{}", linked.link.owner, linked.link.name);

        if deploy
            .commit_repository
            .as_deref()
            .is_some_and(|named| !named.eq_ignore_ascii_case(&repository))
        {
            tracing::info!(
                deploy = deploy.id,
                project = deploy.project_id.get(),
                "The deploy names another repository than the repository link. The scan changed no issue."
            );
            let text = format!("The deploy names another repository than `{repository}`. Mothtrap changed no issue.");
            return save(&deploy, Scan::state("repository_mismatch").detail(&text)).await;
        }

        let Some(previous) = deploys::previous_before(&deploy, &head).await? else {
            return save(&deploy, Scan::state("no_previous").detail(NO_PREVIOUS)).await;
        };
        let Some(release) = Release::find(deploy.release_id).await? else {
            return Ok(());
        };

        match read_range(&linked, &previous.sha, &head).await {
            Ok(Range::Ahead(commits)) => {
                let read = commits.len();
                let resolved = apply(&deploy, &linked.link, &release, commits).await?;
                save(&deploy, Scan::state("done").counts(read, resolved)).await
            }
            Ok(Range::Rollback(status)) => {
                tracing::info!(
                    deploy = deploy.id,
                    project = deploy.project_id.get(),
                    status = %status,
                    "The deploy scan found a rollback or a branch change, and changed no issue."
                );
                save(&deploy, Scan::state("rollback").detail(ROLLBACK)).await
            }
            Err(GithubError::RateLimited { reset_at }) => {
                let now = laravel::now().timestamp().as_second();
                let wait = reset_at.map_or(60, |reset| (reset - now).clamp(1, 3600));
                attempt.release(Duration::from_secs(wait.unsigned_abs()));

                Ok(())
            }
            Err(GithubError::Forbidden) => {
                let text = format!(
                    "The GitHub App cannot read `{repository}`. Add the repository to the installation on GitHub."
                );
                save(&deploy, Scan::state("no_access").detail(&text)).await
            }
            Err(GithubError::NotFound | GithubError::Unprocessable) => {
                let text = format!(
                    "GitHub cannot compare the commits `{}` and `{}`. Mothtrap changed no issue.",
                    short_sha(&previous.sha),
                    short_sha(&head)
                );
                save(&deploy, Scan::state("no_commit").detail(&text)).await
            }
            Err(GithubError::TooLarge) => save(&deploy, Scan::state("too_large").detail(TOO_LARGE)).await,
            Err(error) => Err(laravel::Error::from(error)),
        }
    }

    async fn failed(self, error: &laravel::Error) {
        let reason = error
            .downcast_ref::<GithubError>()
            .map_or_else(|| "The deploy scan failed.".to_owned(), ToString::to_string);

        let saved = match Deploy::find(self.deploy_id).await {
            Ok(Some(deploy)) => save(&deploy, Scan::state("failed").detail(&reason)).await,
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };

        if let Err(error) = saved {
            tracing::warn!(deploy = self.deploy_id, error = %error, "The failed deploy scan was not saved.");
        }
    }
}

/// Writes one `deploy_commit_scans` row for each new deploy with a commit, and queues one job for
/// each deploy that the server got in the last 24 hours. An older deploy gets the state `skipped`.
/// The schedule runs it every minute. Returns the number of queued jobs.
pub async fn queue_new() -> laravel::Result<usize> {
    let newest: Option<i64> = db::table("deploy_commit_scans").max("deploy_id").await?;
    let floor = newest.map_or(0, |id| (id - LOOKBACK_IDS).max(0));
    let candidates = Deploy::query()
        .filter(Deploy::id.gt(floor) & Deploy::commit_sha.is_not_null())
        .order_by(Deploy::id.asc())
        .limit(QUEUE_BATCH as u64 + LOOKBACK_IDS.unsigned_abs())
        .get()
        .await?;

    if candidates.is_empty() {
        return Ok(0);
    }

    let ids: Vec<i64> = candidates.iter().map(|deploy| deploy.id).collect();
    let scanned: HashSet<i64> = db::table("deploy_commit_scans")
        .filter(col("deploy_id").is_in(ids))
        .pluck::<i64>("deploy_id")
        .await?
        .into_iter()
        .collect();
    let oldest = laravel::now().timestamp() - SignedDuration::from_hours(MAX_AGE_HOURS);
    let mut queued = 0;

    for deploy in candidates
        .into_iter()
        .filter(|deploy| !scanned.contains(&deploy.id))
        .take(QUEUE_BATCH)
    {
        if deploy.created_at.unwrap_or(deploy.deployed_at) < oldest {
            insert_state(&deploy, "skipped", Some(TOO_OLD)).await?;
            continue;
        }

        // In the transaction, the queue gets the job after the commit of the state row.
        let inserted = transaction::write(async |_| {
            let inserted = insert_state(&deploy, "queued", None).await?;

            if inserted {
                ScanReleaseCommits { deploy_id: deploy.id }.dispatch().await?;
            }

            Ok(inserted)
        })
        .await?;

        queued += usize::from(inserted);
    }

    Ok(queued)
}

/// The commits between the previous deploy and the deploy.
enum Range {
    /// The commits of the deploy, oldest first. `identical` gives no commit.
    Ahead(Vec<ListedCommit>),
    /// `behind` or `diverged`.
    Rollback(String),
}

/// Reads the compare of `base...head`, up to 1,000 commits.
async fn read_range(linked: &LinkedRepository, base: &str, head: &str) -> Result<Range, GithubError> {
    let (app, link) = (&linked.app, &linked.link);
    let mut commits: Vec<ListedCommit> = Vec::new();

    for page in 1..=MAX_PAGES {
        let answer = tokens::with_token(
            app,
            &linked.installation,
            &Scope::contents_read(linked.repository_id),
            |token| async move { client::compare(app, &token, &link.owner, &link.name, base, head, page).await },
        )
        .await?;

        match answer.status.as_str() {
            "ahead" => {}
            "identical" => return Ok(Range::Ahead(Vec::new())),
            status => return Ok(Range::Rollback(status.to_owned())),
        }

        let count = answer.commits.len();
        commits.extend(answer.commits);

        if count < COMPARE_PER_PAGE || commits.len() >= answer.total_commits {
            break;
        }
    }

    Ok(Range::Ahead(commits))
}

/// Applies the fix references of the commits to the issues of the project, oldest commit first.
/// Returns the number of resolved issues.
async fn apply(
    deploy: &Deploy,
    link: &ProjectRepository,
    release: &Release,
    commits: Vec<ListedCommit>,
) -> laravel::Result<usize> {
    let references: Vec<(IssueId, CommitRef)> = commits
        .into_iter()
        .filter_map(|commit| {
            let ids = refs::for_instance(&commit.commit.message);
            (!ids.is_empty()).then(|| commit_ref(link, commit).map(|commit| (ids, commit)))?
        })
        .flat_map(|(ids, commit)| ids.into_iter().map(move |id| (id, commit.clone())))
        .collect();

    if references.is_empty() {
        return Ok(0);
    }

    let project_issues = issues_of_project(deploy.project_id, &references).await?;
    let mut resolved = 0;

    for (issue_id, commit) in references
        .iter()
        .filter(|(issue_id, _)| project_issues.contains(issue_id))
        .take(MAX_REFERENCES)
    {
        let outcome = commits::resolve_in_release(deploy.project_id, *issue_id, commit, &release.version).await?;

        if outcome == Outcome::Resolved {
            resolved += 1;
        }
    }

    Ok(resolved)
}

/// The ids of the references that are issues of the project. An id of another project, or of no
/// issue, is left out.
async fn issues_of_project(
    project_id: ProjectId,
    references: &[(IssueId, CommitRef)],
) -> laravel::Result<HashSet<IssueId>> {
    let mut ids: Vec<IssueId> = references.iter().map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut found = HashSet::new();

    for chunk in ids.chunks(500) {
        let rows: Vec<i64> = db::table("issues")
            .filter(col("project_id").eq(project_id))
            .filter(col("id").is_in(chunk.to_vec()))
            .pluck::<i64>("id")
            .await?;
        found.extend(rows.into_iter().map(IssueId::new));
    }

    Ok(found)
}

/// The commit as an actor. The URL comes from the link and the SHA, never from the answer of
/// GitHub. The message keeps its first line, and the author keeps the login only.
fn commit_ref(link: &ProjectRepository, commit: ListedCommit) -> Option<CommitRef> {
    let sha = suspects::full_sha(&commit.sha)?;

    Some(CommitRef {
        repository: format!("{}/{}", link.owner, link.name),
        url: code_links::commit_url(link, &sha).unwrap_or_default(),
        message: suspects::first_line(&commit.commit.message),
        author_login: commit
            .author
            .map(|account| suspects::cut(&account.login, suspects::MAX_NAME_CHARS)),
        pull_request_number: None,
        source: ReferenceSource::DeployScan,
        sha,
    })
}

/// The state of one scan.
struct Scan<'a> {
    status: &'a str,
    detail: Option<&'a str>,
    commits: usize,
    resolved: usize,
}

impl<'a> Scan<'a> {
    fn state(status: &'a str) -> Self {
        Self {
            status,
            detail: None,
            commits: 0,
            resolved: 0,
        }
    }

    fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    fn counts(mut self, commits: usize, resolved: usize) -> Self {
        self.commits = commits;
        self.resolved = resolved;
        self
    }
}

/// Saves the state of the scan of the deploy.
async fn save(deploy: &Deploy, scan: Scan<'_>) -> laravel::Result<()> {
    let now = utc::now();

    db::table("deploy_commit_scans")
        .upsert(
            values! {
                deploy_id: deploy.id,
                project_id: deploy.project_id,
                status: scan.status,
                commits: i64::try_from(scan.commits).unwrap_or(i64::MAX),
                resolved: i64::try_from(scan.resolved).unwrap_or(i64::MAX),
                detail: scan.detail,
                created_at: now,
                checked_at: now,
            },
            ["deploy_id"],
            ["status", "commits", "resolved", "detail", "checked_at"],
        )
        .await?;

    Ok(())
}

/// Inserts the first state of a deploy, and returns false when the deploy has a state.
async fn insert_state(deploy: &Deploy, status: &str, detail: Option<&str>) -> laravel::Result<bool> {
    let inserted = db::table("deploy_commit_scans")
        .insert_or_ignore(values! {
            deploy_id: deploy.id,
            project_id: deploy.project_id,
            status: status,
            detail: detail,
            created_at: utc::now(),
        })
        .await?;

    Ok(inserted > 0)
}
