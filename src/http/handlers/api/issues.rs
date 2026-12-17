//! `/api/v1/projects/{project}/issues` and `/api/v1/issues/{issue}`: list, show and change issues,
//! list their events, and read and write their comments.

use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes, ValidatesRequest};
use serde_json::{Value, json};

use super::projects::PageQuery;
use super::{bad_cursor, data, json_with_status};
use crate::actions::issues::{self, IssueStateChange, StateChangeInput};
use crate::models::{Issue, IssueComment, IssueStatus, User};
use crate::queries::issue_detail;
use crate::queries::issue_search::{IssueFilters, QueryParams};
use crate::queries::keyset_pages::{self, EventRow};
use crate::services::api_tokens::ApiToken;
use crate::services::page;
use crate::support::utc;

/// `GET /api/v1/projects/{project}/issues`: the issues of a project with the filters of the
/// dashboard. The default is the unresolved issues, the most recent first.
pub async fn index(token: ApiToken, Params(project_id): Params<u64>, request: Request) -> laravel::Result<Response> {
    let (project, _) = super::project(&token, project_id).await?;
    let params = QueryParams::parse(request.uri().query());
    let filters = IssueFilters::from_params(&params)
        .map_err(|invalid| laravel::Error::from(InvalidInput::new().with(invalid.filter, invalid.message)))?;
    let page = keyset_pages::issues(
        project.id,
        &filters,
        page::per_page(params.text("per_page")),
        params.text("cursor"),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let data = issue_detail::issue_fields_many(&page.items).await?;

    Ok(Json(page.into_page(data)).into_response())
}

/// The query of `GET /api/v1/issues/{issue}`.
#[laravel::query]
pub struct ShowQuery {
    pub event: Option<String>,
}

/// `GET /api/v1/issues/{issue}`: the issue with its latest event, or the event of `?event=`.
pub async fn show(
    token: ApiToken,
    Params(issue_id): Params<u64>,
    Query(query): Query<ShowQuery>,
) -> laravel::Result<Response> {
    let (issue, _, _) = super::issue(&token, issue_id).await?;
    let event = match query.event.as_deref().filter(|event| !event.is_empty()) {
        Some(event_id) => Some(issue_detail::selected_event(&issue, event_id).await?),
        None => None,
    };

    data(issue_detail::for_issue(&issue, event).await?)
}

/// The fields of a state change of the API, the same as the dashboard.
#[laravel::input]
pub struct ApiStateChange {
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub assignee_id: Sometimes<Option<i64>>,
}

impl ValidatesRequest for ApiStateChange {
    /// A user who cannot see the issue gets 404 before the input is validated.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let token = request.extension::<ApiToken>().or_abort(StatusCode::UNAUTHORIZED)?;
        let issue_id = route_id(request, "issue")?;
        super::issue(token, issue_id).await?;

        Ok(true)
    }
}

fn route_id(request: &Request, name: &str) -> laravel::Result<u64> {
    request
        .route(name)
        .and_then(|id| id.parse::<u64>().ok())
        .or_abort(StatusCode::NOT_FOUND)
}

/// `PATCH /api/v1/issues/{issue}`: changes the status, the release of a resolve, the end of a
/// mute or the assignee.
pub async fn update(
    token: ApiToken,
    Params(issue_id): Params<u64>,
    Valid(input): Valid<ApiStateChange>,
) -> laravel::Result<Response> {
    let (issue, project, _) = super::issue(&token, issue_id).await?;
    let change = IssueStateChange::from_input(&StateChangeInput {
        status: input.status,
        in_release: input.in_release,
        in_next_release: input.in_next_release,
        muted_until: input.muted_until,
        assignee_id: input.assignee_id,
    })?;

    issues::change_one(&project, issue.id, &token.user, &change).await?;
    let issue = Issue::find(issue.id).await?.or_abort(StatusCode::NOT_FOUND)?;

    data(issue_detail::issue_fields(&issue).await?)
}

/// `GET /api/v1/issues/{issue}/events`: the stored events of the issue, newest first.
pub async fn events(
    token: ApiToken,
    Params(issue_id): Params<u64>,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    let (issue, _, _) = super::issue(&token, issue_id).await?;
    let page = keyset_pages::issue_events(
        issue.id,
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
pub async fn comments(token: ApiToken, Params(issue_id): Params<u64>) -> laravel::Result<Response> {
    let (issue, _, _) = super::issue(&token, issue_id).await?;
    let comments = IssueComment::query()
        .filter(IssueComment::issue_id.eq(issue.id))
        .order_by(IssueComment::id.asc())
        .get()
        .await?;
    let users = issue_detail::users_by_id(comments.iter().filter_map(|comment| comment.user_id).collect()).await?;
    let list: Vec<Value> = comments
        .iter()
        .map(|comment| comment_fields(comment, comment.user_id.and_then(|id| users.get(&id))))
        .collect();

    data(list)
}

/// A plain-text comment of 1 to 10,000 characters.
#[laravel::input]
pub struct NewComment {
    #[validate(required, max_length(10000))]
    pub body: String,
}

impl ValidatesRequest for NewComment {
    /// A user who cannot see the issue gets 404 before the input is validated.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let token = request.extension::<ApiToken>().or_abort(StatusCode::UNAUTHORIZED)?;
        let issue_id = route_id(request, "issue")?;
        super::issue(token, issue_id).await?;

        Ok(true)
    }
}

/// `POST /api/v1/issues/{issue}/comments`: adds a comment as the token user. Each request adds a
/// new comment.
pub async fn comment(
    token: ApiToken,
    Params(issue_id): Params<u64>,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Response> {
    let (issue, project, _) = super::issue(&token, issue_id).await?;
    let id = issues::comment(&project, issue.id, &token.user, &input.body).await?;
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
