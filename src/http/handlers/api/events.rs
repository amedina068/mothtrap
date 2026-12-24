//! `GET /api/v1/projects/{project}/events/{eventId}`: one event of the project by its event id.

use laravel::prelude::*;

use serde::Deserialize;

use super::data;
use crate::http::access::ApiProject;
use crate::models::Issue;
use crate::queries::issue_detail;
use crate::support::event_id;

/// The `{event}` of the route: the SDK event id, with or without hyphens.
#[derive(Deserialize)]
pub struct EventParam {
    event: String,
}

/// The event with its issue, in the shape of "Get an issue". The id has hyphens or not.
pub async fn show(
    ApiProject { member, .. }: ApiProject,
    Params(EventParam { event }): Params<EventParam>,
) -> laravel::Result<Response> {
    let project = member.project;
    let event_id = event_id::parse(&event).or_abort(StatusCode::NOT_FOUND)?;
    let event = issue_detail::event_in_project(project.id, event_id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let issue = Issue::find_live(event.issue_id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    data(issue_detail::for_issue(&issue, Some(event)).await?)
}
