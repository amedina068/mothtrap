//! The state changes of the issue page and the bulk actions of the issue list. Each one calls the
//! shared action in `crate::actions::issues` and flashes a toast.

use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::json;

use crate::actions::issues::{self, IssueStateChange, MuteEnd, StateChangeInput};
use crate::http::access::ProjectIssue;
use crate::models::{IssueId, IssueStatus, MuteCondition, User};
use crate::services::project_access::ProjectMember;
use crate::services::short_ids;

/// `POST /projects/{project}/issues/{issue}/status`.
pub async fn status(
    Authenticated(user): Authenticated<User>,
    issue: ProjectIssue,
    Valid(input): Valid<StateChangeInput>,
) -> laravel::Result<Redirect> {
    change(user, issue, input).await
}

/// `POST /projects/{project}/issues/{issue}/assignee`. It takes the same fields as `status`.
pub async fn assignee(
    Authenticated(user): Authenticated<User>,
    issue: ProjectIssue,
    Valid(input): Valid<StateChangeInput>,
) -> laravel::Result<Redirect> {
    change(user, issue, input).await
}

/// The fields of a bulk change: the ids of at most 100 issues and the fields of `status`.
#[laravel::input]
#[validate(authenticated)]
pub struct BulkStateChangeInput {
    #[validate(required, max_items(100))]
    pub ids: Vec<i64>,
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub mute_condition: Option<MuteCondition>,
    pub mute_count: Option<i64>,
    pub assignee_id: Sometimes<Option<i64>>,
}

/// `POST /projects/{project}/issues/bulk`: one change for the selected issues of the page.
pub async fn bulk(
    Authenticated(user): Authenticated<User>,
    member: ProjectMember,
    Valid(input): Valid<BulkStateChangeInput>,
) -> laravel::Result<Redirect> {
    let change = IssueStateChange::from_input(&StateChangeInput {
        status: input.status,
        in_release: input.in_release,
        in_next_release: input.in_next_release,
        muted_until: input.muted_until,
        mute_condition: input.mute_condition,
        mute_count: input.mute_count,
        assignee_id: input.assignee_id,
    })?;

    let ids: Vec<IssueId> = input.ids.iter().copied().map(IssueId::new).collect();
    let count = issues::change_many(&member.project, &ids, &user, &change).await?;
    let noun = if count == 1 { "issue" } else { "issues" };
    let message = match change.status {
        Some(IssueStatus::Resolved) => format!("{count} {noun} resolved."),
        Some(IssueStatus::Unresolved) => format!("{count} {noun} unresolved."),
        Some(IssueStatus::Muted) => match (change.mute_end, count) {
            (Some(MuteEnd::Worse), 1) => "1 issue muted. It comes back if it gets worse.".to_owned(),
            (Some(MuteEnd::Worse), _) => format!("{count} issues muted. Each one comes back if it gets worse."),
            _ => format!("{count} {noun} muted."),
        },
        None if change.assignee_id.is_none() => format!("Assignee removed from {count} {noun}."),
        None => format!("{count} {noun} assigned."),
    };

    toast(&message)?;

    Ok(Redirect::back())
}

async fn change(user: User, target: ProjectIssue, input: StateChangeInput) -> laravel::Result<Redirect> {
    let change = IssueStateChange::from_input(&input)?;
    let issue = issues::change_one(&target.member.project, target.issue.id, &user, &change).await?;

    // The toast can show over another issue, so it names the issue.
    let name = short_ids::format(issue.id);
    let message = match change.status {
        Some(IssueStatus::Resolved) => match &issue.resolved_in_release {
            None => format!("{name} resolved."),
            Some(release) if issue.resolved_in_next_release => {
                format!("{name} resolved in the next release after {release}.")
            }
            Some(release) => format!("{name} resolved in {release}."),
        },
        Some(IssueStatus::Unresolved) => format!("{name} unresolved."),
        Some(IssueStatus::Muted) if change.mute_end == Some(MuteEnd::Worse) => {
            format!("{name} muted. It comes back if it gets worse.")
        }
        Some(IssueStatus::Muted) => format!("{name} muted."),
        None if issue.assigned_user_id.is_none() => format!("Assignee removed from {name}."),
        None => format!("{name} assigned."),
    };

    toast(&message)?;

    Ok(Redirect::back())
}

fn toast(message: &str) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": "success", "message": message }))
}
