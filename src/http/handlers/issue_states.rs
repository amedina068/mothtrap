//! The state changes of the issue page and the bulk actions of the issue list. Each one calls the
//! shared action in `crate::actions::issues` and flashes a toast.

use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidatesRequest};
use serde_json::json;

use crate::actions::issues::{self, IssueStateChange, StateChangeInput};
use crate::models::{IssueId, IssueStatus, ProjectId, User};
use crate::services::project_access;

impl ValidatesRequest for StateChangeInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        authorize_route(request).await
    }
}

/// The view-or-404 check of the issue routes, before the input is decoded.
pub(crate) async fn authorize_route(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let id = |name: &str| {
        request
            .route(name)
            .map(|value| value.parse::<i64>().map_err(|_| laravel::abort(404)))
            .transpose()
    };
    let project_id = id("project")?.ok_or_else(|| laravel::abort(404))?;
    let member = project_access::project(&user, ProjectId::new(project_id)).await?;

    if let Some(issue_id) = id("issue")? {
        project_access::issue(&member.project, IssueId::new(issue_id)).await?;
    }

    Ok(true)
}

/// `POST /projects/{project}/issues/{issue}/status`.
pub async fn status(
    Authenticated(user): Authenticated<User>,
    Params((project_id, issue_id)): Params<(ProjectId, IssueId)>,
    Valid(input): Valid<StateChangeInput>,
) -> laravel::Result<Redirect> {
    change(user, project_id, issue_id, input).await
}

/// `POST /projects/{project}/issues/{issue}/assignee`. It takes the same fields as `status`.
pub async fn assignee(
    Authenticated(user): Authenticated<User>,
    Params((project_id, issue_id)): Params<(ProjectId, IssueId)>,
    Valid(input): Valid<StateChangeInput>,
) -> laravel::Result<Redirect> {
    change(user, project_id, issue_id, input).await
}

/// The fields of a bulk change: the ids of at most 100 issues and the fields of `status`.
#[laravel::input]
pub struct BulkStateChangeInput {
    #[validate(required, max_items(100))]
    pub ids: Vec<i64>,
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub assignee_id: Sometimes<Option<i64>>,
}

impl ValidatesRequest for BulkStateChangeInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        authorize_route(request).await
    }
}

/// `POST /projects/{project}/issues/bulk`: one change for the selected issues of the page.
pub async fn bulk(
    Authenticated(user): Authenticated<User>,
    Params(project_id): Params<ProjectId>,
    Valid(input): Valid<BulkStateChangeInput>,
) -> laravel::Result<Redirect> {
    let member = project_access::project(&user, project_id).await?;
    let change = IssueStateChange::from_input(&StateChangeInput {
        status: input.status,
        in_release: input.in_release,
        in_next_release: input.in_next_release,
        muted_until: input.muted_until,
        assignee_id: input.assignee_id,
    })?;

    let ids: Vec<IssueId> = input.ids.iter().copied().map(IssueId::new).collect();
    let count = issues::change_many(&member.project, &ids, &user, &change).await?;
    let noun = if count == 1 { "issue" } else { "issues" };
    let message = match change.status {
        Some(IssueStatus::Resolved) => format!("{count} {noun} resolved."),
        Some(IssueStatus::Unresolved) => format!("{count} {noun} unresolved."),
        Some(IssueStatus::Muted) => format!("{count} {noun} muted."),
        None if change.assignee_id.is_none() => format!("Assignee removed from {count} {noun}."),
        None => format!("{count} {noun} assigned."),
    };

    toast(&message)?;

    Ok(Redirect::back())
}

async fn change(
    user: User,
    project_id: ProjectId,
    issue_id: IssueId,
    input: StateChangeInput,
) -> laravel::Result<Redirect> {
    let member = project_access::project(&user, project_id).await?;
    let change = IssueStateChange::from_input(&input)?;
    let issue = issues::change_one(&member.project, issue_id, &user, &change).await?;

    let message = match change.status {
        Some(IssueStatus::Resolved) => match &issue.resolved_in_release {
            None => "Issue resolved.".to_owned(),
            Some(release) if issue.resolved_in_next_release => {
                format!("Issue resolved in the next release after {release}.")
            }
            Some(release) => format!("Issue resolved in {release}."),
        },
        Some(IssueStatus::Unresolved) => "Issue unresolved.".to_owned(),
        Some(IssueStatus::Muted) => "Issue muted.".to_owned(),
        None if issue.assigned_user_id.is_none() => "Assignee removed.".to_owned(),
        None => "Issue assigned.".to_owned(),
    };

    toast(&message)?;

    Ok(Redirect::back())
}

fn toast(message: &str) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": "success", "message": message }))
}
