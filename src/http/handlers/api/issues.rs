//! `/api/v1/projects/{project}/issues` and `/api/v1/issues/{issue}`: list, show, change and delete issues,
//! list their events, and read and write their comments.

use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes, invalid};
use serde_json::{Value, json};

use super::projects::PageQuery;
use super::{bad_cursor, data, forbidden, json_with_status};
use crate::actions::issues::change_state::{self, NOT_A_MEMBER};
use crate::actions::issues::{self, IssueStateChange, StateChangeInput};
use crate::http::access::{ApiIssue, ApiProject};
use crate::models::{Issue, IssueComment, IssueStatus, MuteCondition, Project, User};
use crate::queries::issue_detail;
use crate::queries::issue_search::{self, API_PARAMETERS, IssueFilters, QueryParams};
use crate::queries::keyset_pages::{self, EventRow};
use crate::services::suspect_commits::{self, Viewer};
use crate::services::{issue_tickets, page, project_access};
use crate::support::utc;

/// `GET /api/v1/projects/{project}/issues`: the issues of a project with the filters of the
/// dashboard. The default is the unresolved issues, the most recent first. A parameter with a name
/// that the list does not have is an error, so a client does not read the full list as a match.
pub async fn index(ApiProject { token, member }: ApiProject, request: Request) -> laravel::Result<Response> {
    let project = member.project;
    let params = QueryParams::parse(request.uri().query());

    if let Some(name) = params.unknown(&API_PARAMETERS) {
        let message = format!("The list has no {name} filter.");

        return Err(InvalidInput::new().with(name.to_owned(), message).into());
    }

    let filters = IssueFilters::from_params(&params)
        .map_err(|invalid| laravel::Error::from(InvalidInput::new().with(invalid.filter, invalid.message)))?
        .for_viewer(token.user.id);
    let page = keyset_pages::issues(
        &[project.id],
        &filters,
        page::per_page(params.text("per_page")),
        params.text("cursor"),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let data = issue_detail::issue_fields_many(&page.items).await?;
    let mut body = serde_json::to_value(page.into_page(data))?;
    // Only while the job adds the old events: the answer does not have all of them.
    if let Some(percent) = issue_search::indexing_percent(&filters).await? {
        body["meta"]["indexing"] = percent.into();
    }

    Ok(Json(body).into_response())
}

/// The query of `GET /api/v1/issues/{issue}`.
#[laravel::query]
pub struct ShowQuery {
    pub event: Option<String>,
}

/// `GET /api/v1/issues/{issue}`: the issue with its latest event, or the event of `?event=`.
pub async fn show(ApiIssue { issue, .. }: ApiIssue, Query(query): Query<ShowQuery>) -> laravel::Result<Response> {
    let event = match query.event.as_deref().filter(|event| !event.is_empty()) {
        Some(event_id) => Some(issue_detail::selected_event(&issue, event_id).await?),
        None => None,
    };

    let mut detail = issue_detail::for_issue(&issue, event).await?;
    detail["tickets"] = Value::Array(issue_tickets::fields(issue.id).await?);
    detail["suspect_commits"] = suspect_commits::for_issue(&issue, Viewer::Token)
        .await?
        .unwrap_or(Value::Null);

    data(detail)
}

/// The fields of a state change of the API, the same as the dashboard. The route needs an API token,
/// and the `ApiIssue` argument of `update` checks the access to the issue before validation.
#[laravel::input]
#[validate(anyone)]
pub struct ApiStateChange {
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub mute_condition: Option<MuteCondition>,
    pub mute_count: Option<i64>,
    pub assignee_id: Sometimes<Option<i64>>,
    #[validate(max_length(255))]
    pub assignee_email: Sometimes<Option<String>>,
}

/// `PATCH /api/v1/issues/{issue}`: changes the status, the release of a resolve, the end of a
/// mute or the assignee.
pub async fn update(
    ApiIssue { token, issue, member }: ApiIssue,
    Valid(input): Valid<ApiStateChange>,
) -> laravel::Result<Response> {
    let project = member.project;
    let assignee_id = assignee(&project, input.assignee_id, input.assignee_email).await?;
    let change = IssueStateChange::from_input(&StateChangeInput {
        status: input.status,
        in_release: input.in_release,
        in_next_release: input.in_next_release,
        muted_until: input.muted_until,
        mute_condition: input.mute_condition,
        mute_count: input.mute_count,
        assignee_id,
    })?;

    issues::change_one(&project, issue.id, &token.user, &change).await?;
    let issue = Issue::find_live(issue.id).await?.or_abort(StatusCode::NOT_FOUND)?;

    data(issue_detail::issue_fields(&issue).await?)
}

/// The query of `DELETE /api/v1/issues/{issue}`. Text, so a value that is not a boolean is an error:
/// the request then deletes nothing.
#[laravel::query]
pub struct DeleteQuery {
    pub discard: Option<String>,
}

/// `DELETE /api/v1/issues/{issue}`: deletes the issue with its events, comments and activity. With
/// `?discard=true`, the ingest also discards the next events of the group. The token user must be an
/// admin or an owner.
pub async fn destroy(
    ApiIssue { token, issue, member }: ApiIssue,
    Query(query): Query<DeleteQuery>,
) -> laravel::Result<Response> {
    if member.role < project_access::MANAGE {
        return Err(forbidden());
    }
    let discard = match query.discard.as_deref().map(str::trim) {
        None | Some("" | "false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => invalid!(discard => "The discard field must be true or false."),
    };

    issues::delete(&member.project, &[issue.id], &token.user, discard).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The assignee of a change: `assignee_id` as sent, or the member of the organization with
/// `assignee_email`. A null or empty email removes the assignee, as `assignee_id: null` does. An
/// unknown email gets the same error as the email of another organization.
async fn assignee(
    project: &Project,
    id: Sometimes<Option<i64>>,
    email: Sometimes<Option<String>>,
) -> laravel::Result<Sometimes<Option<i64>>> {
    let Sometimes::Present(email) = email else {
        return Ok(id);
    };

    if !id.is_missing() {
        return Err(InvalidInput::new()
            .with(
                "assignee_email",
                "The assignee_email field prohibits assignee_id from being present.",
            )
            .with(
                "assignee_id",
                "The assignee_id field prohibits assignee_email from being present.",
            )
            .into());
    }

    let email = email.as_deref().map(str::trim).unwrap_or_default();

    if email.is_empty() {
        return Ok(Sometimes::Present(None));
    }

    match change_state::member_by_email(project.organization_id, email).await? {
        Some(user_id) => Ok(Sometimes::Present(Some(user_id.get()))),
        None => invalid!(assignee_email => NOT_A_MEMBER),
    }
}

/// `GET /api/v1/issues/{issue}/events`: the stored events of the issue, newest first.
pub async fn events(ApiIssue { issue, .. }: ApiIssue, Query(query): Query<PageQuery>) -> laravel::Result<Response> {
    let page = keyset_pages::issue_events(
        issue.id,
        None,
        None,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let data: Vec<Value> = page.items.iter().map(event_fields).collect();

    Ok(Json(page.into_page(data)).into_response())
}

fn event_fields(event: &EventRow) -> Value {
    json!({
        "event_id": event.event_id.to_string(),
        "issue_id": event.issue_id,
        "received_at": utc::iso(event.received_at),
        "occurred_at": utc::iso_opt(event.occurred_at),
        "environment": event.environment,
        "release": event.release,
        "level": event.level,
        "platform": event.platform,
        "user_id": event.user_id,
        "payload_size": event.payload_size,
    })
}

/// `GET /api/v1/issues/{issue}/comments`: the comments, oldest first, with no pagination.
pub async fn comments(ApiIssue { issue, .. }: ApiIssue) -> laravel::Result<Response> {
    let comments = issue_detail::comments(issue.id).await?;
    let users = issue_detail::users_by_id(comments.iter().filter_map(|comment| comment.user_id).collect()).await?;
    let list: Vec<Value> = comments
        .iter()
        .map(|comment| comment_fields(comment, comment.user_id.and_then(|id| users.get(&id))))
        .collect();

    data(list)
}

/// A plain-text comment of 1 to 10,000 characters. The route needs an API token, and the `ApiIssue`
/// argument of `comment` checks the access to the issue before validation.
#[laravel::input]
#[validate(anyone)]
pub struct NewComment {
    #[validate(required, max_length(10000))]
    pub body: String,
}

/// `POST /api/v1/issues/{issue}/comments`: adds a comment as the token user. Each request adds a
/// new comment.
pub async fn comment(
    ApiIssue { token, issue, member }: ApiIssue,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Response> {
    let id = issues::comment(&member.project, issue.id, &token.user, &input.body).await?;
    let created = IssueComment::find(id).await?.or_abort(StatusCode::NOT_FOUND)?;

    Ok(json_with_status(
        StatusCode::CREATED,
        json!({ "data": comment_fields(&created, Some(&token.user)) }),
    ))
}

/// The fields of a comment and its author. A deleted author is `null`.
fn comment_fields(comment: &IssueComment, user: Option<&User>) -> Value {
    json!({
        "id": comment.id,
        "body": comment.body,
        "user": user.map(|user| json!({ "id": user.id, "name": user.name })),
        "created_at": utc::iso_opt(comment.created_at),
    })
}
