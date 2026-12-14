//! The REST API under `/api/v1`, as `routes/api.php` of the PHP app. Each request needs an API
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
    laravel::abort_with(403, UNAUTHORIZED)
}

/// The 422 of a cursor that this app did not sign.
pub fn bad_cursor() -> laravel::Error {
    InvalidInput::new().with("cursor", BAD_CURSOR).into()
}

/// The project of the route when the token user can see it, and the role of the user. Else 404.
pub async fn project(token: &ApiToken, project_id: u64) -> laravel::Result<(Project, Role)> {
    let id = i64::try_from(project_id).map_err(|_| laravel::abort(404))?;

    project_access::find(&token.user, id).await
}

/// The issue of the route when the token user can see its project. Else 404.
pub async fn issue(token: &ApiToken, issue_id: u64) -> laravel::Result<(Issue, Project, Role)> {
    let id = i64::try_from(issue_id).map_err(|_| laravel::abort(404))?;
    let issue = Issue::find(id).await?.or_abort(404)?;
    let (project, role) = project_access::find(&token.user, issue.project_id).await?;

    Ok((issue, project, role))
}

/// A JSON answer with a status.
pub fn json_with_status(status: u16, body: serde_json::Value) -> Response {
    Json(body)
        .into_response()
        .with_status(StatusCode::from_u16(status).unwrap_or(StatusCode::OK))
}

/// `{"data": ...}`.
pub fn data(value: impl serde::Serialize) -> laravel::Result<Response> {
    Ok(Json(json!({ "data": serde_json::to_value(value)? })).into_response())
}
