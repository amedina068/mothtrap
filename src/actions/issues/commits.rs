//! Resolve by commit: a commit with a fix reference acts on one issue of the project
//! (`.council/github-integration/PLAN.md`, section 7.4). The caller has checked that the commit
//! belongs to the repository link of the project, and gives the release that holds the commit.
//!
//! - The issue must belong to the project. A global id of another project changes nothing.
//! - Each issue and commit writes one `issue_commit_references` row. A second time, the commit
//!   changes nothing, so a second scan of the same range resolves nothing twice.
//! - A user choice wins. A muted issue, an issue resolved with no release and an issue resolved in
//!   a fixed release do not change.
//! - An unresolved issue, and an issue resolved "in the next release", change to "resolved in
//!   release R". The activity row `resolved_by_commit` has no user and holds the commit.
//! - The resolve sends no alert, as a resolve by a user sends none.

use laravel::db::{self, values};

use crate::actions::issues::IssueStateChange;
use crate::actions::issues::change_state::{self, Actor, IssueState};
use crate::models::{CommitRef, IssueId, IssueStatus, ProjectId};
use crate::support::{transaction, utc};

/// What a commit did to an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The issue changed to "resolved in release R".
    Resolved,
    /// The commit named the issue before. Nothing changed.
    Known,
    /// A user choice wins. The reference is saved, the state did not change.
    Kept,
    /// The project has no issue with this id.
    NotFound,
}

/// Applies the commit to the issue of the project, in one transaction.
pub async fn resolve_in_release(
    project_id: ProjectId,
    issue_id: IssueId,
    commit: &CommitRef,
    release: &str,
) -> laravel::Result<Outcome> {
    transaction::write(async |_| {
        let Some(current) = change_state::locked(project_id, &[issue_id]).await?.pop() else {
            return Ok(Outcome::NotFound);
        };

        if !save_reference(project_id, issue_id, commit, Some(release)).await? {
            return Ok(Outcome::Known);
        }

        if !is_open_to_commits(&current) {
            return Ok(Outcome::Kept);
        }

        let change = IssueStateChange {
            status: Some(IssueStatus::Resolved),
            in_release: Some(release.to_owned()),
            in_next_release: false,
            muted_until: None,
            changes_assignee: false,
            assignee_id: None,
        };
        let changed = change_state::change_locked(project_id, current, Actor::Commit(commit), &change).await?;

        Ok(if changed.is_some() {
            Outcome::Resolved
        } else {
            Outcome::Kept
        })
    })
    .await
}

/// An unresolved issue, or an issue resolved "in the next release". A commit gives the exact
/// release of a resolve in the next release.
fn is_open_to_commits(state: &IssueState) -> bool {
    match state.status {
        IssueStatus::Unresolved => true,
        IssueStatus::Resolved => state.resolved_in_next_release,
        IssueStatus::Muted => false,
    }
}

/// Inserts the reference, and returns false when the issue already has a reference to the commit.
async fn save_reference(
    project_id: ProjectId,
    issue_id: IssueId,
    commit: &CommitRef,
    release: Option<&str>,
) -> laravel::Result<bool> {
    let inserted = db::table("issue_commit_references")
        .insert_or_ignore(values! {
            issue_id: issue_id,
            project_id: project_id,
            repository: commit.repository.as_str(),
            sha: commit.sha.as_str(),
            source: commit.source.as_str(),
            pull_request_number: commit.pull_request_number,
            url: commit.url.as_str(),
            message: commit.message.as_str(),
            author_login: commit.author_login.as_deref(),
            release: release,
            created_at: utc::now(),
        })
        .await?;

    Ok(inserted > 0)
}
