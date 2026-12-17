//! `GET /api/v1/projects/{project}/events/{eventId}`: one event of the project by its event id.

use laravel::prelude::*;

use super::data;
use crate::models::{Issue, ProjectId};
use crate::queries::issue_detail;
use crate::services::api_tokens::ApiToken;
use crate::support::event_id;

/// The event with its issue, in the shape of "Get an issue". The id has hyphens or not.
pub async fn show(
    token: ApiToken,
    Params((project_id, event_id)): Params<(ProjectId, String)>,
) -> laravel::Result<Response> {
    let (project, _) = super::project(&token, project_id).await?;
    let event_id = event_id::parse(&event_id).or_abort(StatusCode::NOT_FOUND)?;
    let event = issue_detail::event_in_project(project.id, event_id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let issue = Issue::find(event.issue_id).await?.or_abort(StatusCode::NOT_FOUND)?;

    data(issue_detail::for_issue(&issue, Some(event)).await?)
}
