//! The webhook path of resolve by commit (`.council/github-integration/PLAN.md`, section 7.3, path
//! A). The webhook handler reads the fix references of a `push` to the default branch, or of a
//! pull request merged into the default branch, and queues this job. The job resolves each named
//! issue "in the next release".
//!
//! - The payload holds only the parsed commits: no secret and no webhook body.
//! - The job checks the links again when it runs. Only a project whose link has the installation,
//!   the repository id and the default branch of the delivery, and that `linked::for_project`
//!   accepts, changes. An issue of another project never changes.
//! - The commit URL comes from the link and the SHA, never from the webhook body.

use serde::{Deserialize, Serialize};

use laravel::db::{self, col};
use laravel::queue::{Queueable, job};

use crate::actions::issues::commits;
use crate::integrations::github::linked;
use crate::integrations::github::{refs, suspects};
use crate::models::{CommitRef, IssueId, ProjectId, ProjectRepository, ReferenceSource};
use crate::services::code_links;

/// The most commit references that one delivery applies.
pub const MAX_REFERENCES: usize = 200;

#[derive(Queueable)]
pub struct ApplyCommitReferences {
    /// The `github_installations.id` of the delivery.
    pub installation_id: i64,
    /// The GitHub id of the repository.
    pub repository_id: i64,
    /// The branch of the push, or the base branch of the pull request.
    pub branch: String,
    pub source: ReferenceSource,
    /// The commits with a fix reference, oldest first.
    pub commits: Vec<FixCommit>,
}

/// A commit of a delivery with at least one fix reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixCommit {
    /// 40 lowercase hex characters.
    pub sha: String,
    /// The first line of the commit message, or the title of the pull request.
    pub message: String,
    pub author_login: Option<String>,
    pub pull_request_number: Option<i64>,
    pub issue_ids: Vec<i64>,
}

impl FixCommit {
    /// The commit, when the SHA is a full SHA and the text has a fix reference. `text` is the
    /// whole text to read, and `title` gives the message.
    pub fn new(
        sha: &str,
        text: &str,
        title: &str,
        author_login: Option<&str>,
        pull_request_number: Option<i64>,
    ) -> Option<Self> {
        let sha = suspects::full_sha(sha)?;
        let issue_ids: Vec<i64> = refs::for_instance(text).into_iter().map(IssueId::get).collect();

        (!issue_ids.is_empty()).then(|| Self {
            sha,
            message: suspects::first_line(title),
            author_login: author_login.map(|login| suspects::cut(login, suspects::MAX_NAME_CHARS)),
            pull_request_number,
            issue_ids,
        })
    }
}

#[job(
    name = "mothtrap.github.apply-commit-references",
    tries = 5,
    backoff = [10.seconds(), 60.seconds(), 300.seconds()],
    timeout = 60.seconds(),
)]
impl ApplyCommitReferences {
    async fn handle(self) -> laravel::Result<()> {
        for project_id in linked_projects(self.installation_id, self.repository_id, &self.branch).await? {
            let Some(linked) = linked::for_project(project_id).await? else {
                continue;
            };

            if linked.installation.id != self.installation_id
                || linked.repository_id != self.repository_id
                || linked.link.default_branch != self.branch
            {
                continue;
            }

            apply(&linked.link, self.source, &self.commits).await?;
        }

        Ok(())
    }
}

/// The projects whose link has the installation, the repository id and the default branch.
pub async fn linked_projects(
    installation_id: i64,
    repository_id: i64,
    branch: &str,
) -> laravel::Result<Vec<ProjectId>> {
    let ids: Vec<i64> = db::table("project_repositories")
        .filter(col("github_installation_id").eq(installation_id))
        .filter(col("github_repository_id").eq(repository_id))
        .filter(col("default_branch").eq(branch))
        .order_by(col("project_id").asc())
        .pluck::<i64>("project_id")
        .await?;

    Ok(ids.into_iter().map(ProjectId::new).collect())
}

/// Applies the references of the commits to the issues of the project, oldest commit first.
async fn apply(link: &ProjectRepository, source: ReferenceSource, commits: &[FixCommit]) -> laravel::Result<()> {
    let references: Vec<(IssueId, CommitRef)> = commits
        .iter()
        .flat_map(|commit| {
            let actor = commit_ref(link, source, commit);

            commit
                .issue_ids
                .iter()
                .map(move |id| (IssueId::new(*id), actor.clone()))
        })
        .collect();
    let ids: Vec<IssueId> = references.iter().map(|(id, _)| *id).collect();
    let project_issues = commits::issues_of_project(link.project_id, &ids).await?;

    for (issue_id, commit) in references
        .iter()
        .filter(|(issue_id, _)| project_issues.contains(issue_id))
        .take(MAX_REFERENCES)
    {
        commits::resolve_in_next_release(link.project_id, *issue_id, commit).await?;
    }

    Ok(())
}

/// The commit as an actor, with the repository and the URL of the link.
fn commit_ref(link: &ProjectRepository, source: ReferenceSource, commit: &FixCommit) -> CommitRef {
    CommitRef {
        repository: format!("{}/{}", link.owner, link.name),
        sha: commit.sha.clone(),
        url: code_links::commit_url(link, &commit.sha).unwrap_or_default(),
        message: commit.message.clone(),
        author_login: commit.author_login.clone(),
        pull_request_number: commit.pull_request_number,
        source,
    }
}
