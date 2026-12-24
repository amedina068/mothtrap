//! The delete of an issue, and of the selected issues of the list. An admin or an owner can delete.
//! With `discard`, the ingest also discards the next events of each group.

use laravel::prelude::*;

use crate::actions::issues;
use crate::http::access::ProjectIssue;
use crate::http::toast_success;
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
    issues::delete(&project, &[target.issue.id], &user, input.discard).await?;
    toast_success(message(1, input.discard))?;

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
    let ids: Vec<IssueId> = input.ids.iter().copied().map(IssueId::new).collect();
    let count = issues::delete(&member.project, &ids, &user, input.discard).await?;
    toast_success(message(count, input.discard))?;

    Ok(Redirect::back())
}

fn message(count: usize, discard: bool) -> String {
    match (count, discard) {
        (1, false) => "Issue deleted.".to_owned(),
        (1, true) => "Issue deleted. Mothtrap discards its next events.".to_owned(),
        (_, false) => format!("{count} issues deleted."),
        (_, true) => format!("{count} issues deleted. Mothtrap discards their next events."),
    }
}
