//! The REST API under `/api/v1`. Each request needs an API
//! token in the `Authorization: Bearer` header, and each route needs one token ability.
//!
//! A project or an issue of another organization answers the same 404 as a missing record. A role
//! that is too low for a write answers 403 `This action is unauthorized.`

pub mod events;
pub mod issues;
pub mod projects;
pub mod releases;

use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::{Issue, Project, Role};
use crate::services::api_tokens::ApiToken;
use crate::services::page::BAD_CURSOR;
use crate::services::project_access;

/// The body of a 403 for a role that is too low, as Laravel answers an `AuthorizationException`.
pub const UNAUTHORIZED: &str = "This action is unauthorized.";

/// The 403 of a policy denial.
pub fn forbidden() -> laravel::Error {
    laravel::abort_with(StatusCode::FORBIDDEN, UNAUTHORIZED)
}

/// The 422 of a cursor that this app did not sign.
pub fn bad_cursor() -> laravel::Error {
    InvalidInput::new().with("cursor", BAD_CURSOR).into()
}

/// The project of the route when the token user can see it, and the role of the user. Else 404.
pub async fn project(token: &ApiToken, project_id: u64) -> laravel::Result<(Project, Role)> {
    let id = i64::try_from(project_id).map_err(|_| laravel::abort(StatusCode::NOT_FOUND))?;

    project_access::find(&token.user, id).await
}

/// The issue of the route when the token user can see its project. Else 404.
pub async fn issue(token: &ApiToken, issue_id: u64) -> laravel::Result<(Issue, Project, Role)> {
    let id = i64::try_from(issue_id).map_err(|_| laravel::abort(StatusCode::NOT_FOUND))?;

    project_access::find_issue(&token.user, id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)
}

/// The id of a route parameter. A value that is not a number answers 404, the same as a record
/// that does not exist.
pub fn route_id(request: &Request, name: &str) -> laravel::Result<u64> {
    request
        .route(name)
        .and_then(|id| id.parse::<u64>().ok())
        .or_abort(StatusCode::NOT_FOUND)
}

/// A JSON answer with a status.
pub fn json_with_status(status: StatusCode, body: serde_json::Value) -> Response {
    Json(body).into_response().with_status(status)
}

/// `{"data": ...}`.
pub fn data(value: impl serde::Serialize) -> laravel::Result<Response> {
    Ok(Json(json!({ "data": serde_json::to_value(value)? })).into_response())
}
