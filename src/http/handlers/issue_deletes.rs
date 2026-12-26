//! The delete of an issue, and of the selected issues of the list. An admin or an owner can delete.
//! With `discard`, the ingest also discards the next events of each group.

use laravel::prelude::*;

use crate::actions::issues;
use crate::http::access::ProjectIssue;
use crate::http::{toast_error, toast_success};
use crate::models::{IssueId, User};
use crate::services::project_access::ProjectMember;

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteInput {
    /// True to discard the next events of the group.
    #[serde(default)]
    pub discard: bool,
}

/// `DELETE /projects/{project}/issues/{issue}`. The issue page is gone, so the answer is the list.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    target: ProjectIssue,
    Valid(input): Valid<DeleteInput>,
) -> laravel::Result<Redirect> {
    let project = target.member.project;
    let count = issues::delete(&project, &[target.issue.id], &user, input.discard).await?;
    toast(1, count, input.discard)?;

    Ok(Redirect::to(format!("/projects/{}/issues", project.id)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct BulkDeleteInput {
    #[validate(required, max_items(100))]
    pub ids: Vec<i64>,
    #[serde(default)]
    pub discard: bool,
}

/// `DELETE /projects/{project}/issues/bulk`: at most 100 issues.
pub async fn bulk(
    Authenticated(user): Authenticated<User>,
    member: ProjectMember,
    Valid(input): Valid<BulkDeleteInput>,
) -> laravel::Result<Redirect> {
    let mut ids: Vec<IssueId> = input.ids.iter().copied().map(IssueId::new).collect();
    ids.sort_unstable();
    ids.dedup();
    let count = issues::delete(&member.project, &ids, &user, input.discard).await?;
    toast(ids.len(), count, input.discard)?;

    Ok(Redirect::back())
}

/// Says what the delete did. The page of the browser can be old, so another person can have deleted
/// some of the selected issues, or all of them.
fn toast(selected: usize, deleted: usize, discard: bool) -> laravel::Result<()> {
    if deleted == 0 {
        return toast_error(if selected == 1 {
            "Nothing changed. This issue was already deleted."
        } else {
            "Nothing changed. These issues were already deleted."
        });
    }

    let done = match (deleted, discard) {
        (1, false) => "Issue deleted.".to_owned(),
        (1, true) => "Issue deleted. Mothtrap discards its next events.".to_owned(),
        (_, false) => format!("{deleted} issues deleted."),
        (_, true) => format!("{deleted} issues deleted. Mothtrap discards their next events."),
    };

    toast_success(match selected.saturating_sub(deleted) {
        0 => done,
        1 => format!("{done} 1 other issue was already deleted."),
        others => format!("{done} {others} other issues were already deleted."),
    })
}
