//! The delete of an issue, and of the selected issues of the list. An admin or an owner can delete.
//! With `discard`, the ingest also discards the next events of each group.
//!
//! The history of the browser has the pages of the issue. Each delete clears it, so Back asks the server.
//! The history of a page with no HTTPS is not encrypted, and `issue-history.ts` does it there.

use laravel::inertia;
use laravel::prelude::*;

use crate::actions::issues;
use crate::http::access::ProjectIssue;
use crate::http::{toast_error, toast_success};
use crate::models::{IssueId, ProjectId, User};
use crate::services::project_access::ProjectMember;

/// The longest query string of the list that a delete keeps.
const MAX_LIST_QUERY: usize = 4000;

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteInput {
    /// True to discard the next events of the group.
    #[serde(default)]
    pub discard: bool,
    /// The query string of the list that the user came from: the filters, the sort and the page.
    pub list: Option<String>,
}

/// `DELETE /projects/{project}/issues/{issue}`. The issue page is gone, so the answer is the list, with
/// the filters of the user.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    target: ProjectIssue,
    Valid(input): Valid<DeleteInput>,
) -> laravel::Result<Redirect> {
    let project = target.member.project;
    let count = issues::delete(&project, &[target.issue.id], &user, input.discard).await?;
    toast(1, count, input.discard)?;
    inertia::clear_history()?;

    Ok(Redirect::to(list_url(project.id, input.list.as_deref())))
}

/// The path is always the list of the project, so the text of the browser cannot send the user to
/// another page. A text that is not a query string must not stop the delete, so it changes nothing.
fn list_url(project_id: ProjectId, query: Option<&str>) -> String {
    let path = format!("/projects/{project_id}/issues");
    let query = query.filter(|query| {
        !query.is_empty() && query.len() <= MAX_LIST_QUERY && query.bytes().all(|b| b.is_ascii_graphic())
    });

    match query {
        Some(query) => format!("{path}?{query}"),
        None => path,
    }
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
    inertia::clear_history()?;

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
