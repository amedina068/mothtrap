//! Resolve by commit: a commit with a fix reference acts on one issue of the project
//! (`.council/github-integration/PLAN.md`, section 7.4). The caller has checked that the commit
//! belongs to the repository link of the project.
//!
//! - The issue must belong to the project. A global id of another project changes nothing.
//! - Each issue and commit writes one `issue_commit_references` row. A second time, the commit
//!   changes nothing, so a second scan of the same range, or the push and the pull request of the
//!   same commit, resolve nothing twice.
//! - A user choice wins. A muted issue, an issue resolved with no release and an issue resolved in
//!   a fixed release do not change.
//! - The deploy scan knows the release R that holds the commit (`resolve_in_release`). An
//!   unresolved issue, and an issue resolved "in the next release", change to "resolved in release
//!   R". A reference of a webhook has no release, so the scan of the same commit sets R on the
//!   reference and moves the issue to R.
//! - A webhook does not know the release (`resolve_in_next_release`). An unresolved issue changes
//!   to "resolved in the next release". An issue with no release does not change, because each old
//!   event then reopens it: the commit writes the activity row `commit_referenced` only.
//! - The activity rows have no user and hold the commit. The resolve sends no alert, as a resolve
//!   by a user sends none.

use std::collections::HashSet;

use laravel::db::{self, col, values};

use crate::actions::issues::IssueStateChange;
use crate::actions::issues::change_state::{self, ActivityRow, Actor, IssueState};
use crate::models::{ActivityKind, CommitRef, IssueId, IssueStatus, ProjectId};
use crate::support::{transaction, utc};

/// What a commit did to an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The issue changed to "resolved in release R" or "resolved in the next release".
    Resolved,
    /// The issue has no release. The commit wrote the activity row `commit_referenced` only.
    Referenced,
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

        let saved = save_reference(project_id, issue_id, commit, Some(release)).await?;

        if !saved && !set_release(issue_id, &commit.sha, release).await? {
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
            mute_count: None,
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

/// Applies the commit of a webhook to the issue of the project, in one transaction. The release of
/// the commit is not known yet.
pub async fn resolve_in_next_release(
    project_id: ProjectId,
    issue_id: IssueId,
    commit: &CommitRef,
) -> laravel::Result<Outcome> {
    transaction::write(async |_| {
        let Some(current) = change_state::locked(project_id, &[issue_id]).await?.pop() else {
            return Ok(Outcome::NotFound);
        };

        if !save_reference(project_id, issue_id, commit, None).await? {
            return Ok(Outcome::Known);
        }

        if current.status != IssueStatus::Unresolved {
            return Ok(Outcome::Kept);
        }

        if current.last_release.is_none() {
            reference_only(issue_id, commit).await?;

            return Ok(Outcome::Referenced);
        }

        let change = IssueStateChange {
            status: Some(IssueStatus::Resolved),
            in_release: None,
            in_next_release: true,
            muted_until: None,
            mute_count: None,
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

/// Writes the activity row `commit_referenced` of the commit. The state of the issue does not
/// change.
async fn reference_only(issue_id: IssueId, commit: &CommitRef) -> laravel::Result<()> {
    let row = ActivityRow {
        issue_id,
        kind: ActivityKind::CommitReferenced,
        data: Some(commit.activity_data(None)),
    };

    change_state::record(Actor::Commit(commit), vec![row]).await
}

/// The ids of the list that are issues of the project. An id of another project, or of no issue,
/// is left out.
pub async fn issues_of_project(project_id: ProjectId, ids: &[IssueId]) -> laravel::Result<HashSet<IssueId>> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut found = HashSet::new();

    for chunk in ids.chunks(500) {
        let rows: Vec<i64> = db::table("issues")
            .filter(col("project_id").eq(project_id) & col("deleted_at").is_null())
            .filter(col("id").is_in(chunk.to_vec()))
            .pluck::<i64>("id")
            .await?;
        found.extend(rows.into_iter().map(IssueId::new));
    }

    Ok(found)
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

/// Sets the release on a reference of the commit with no release, which a webhook saved. Returns
/// false when the reference has a release.
async fn set_release(issue_id: IssueId, sha: &str, release: &str) -> laravel::Result<bool> {
    let updated = db::table("issue_commit_references")
        .filter(col("issue_id").eq(issue_id))
        .filter(col("sha").eq(sha))
        .filter(col("release").is_null())
        .update(values! { release: release })
        .await?;

    Ok(updated > 0)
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
