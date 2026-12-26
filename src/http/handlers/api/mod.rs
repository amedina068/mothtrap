//! The REST API under `/api/v1`. Each request needs an API
//! token in the `Authorization: Bearer` header, and each route needs one token ability.
//!
//! A project or an issue of another organization answers the same 404 as a missing record. A role
//! that is too low for a write answers 403 `This action is unauthorized.` The handlers get the
//! project or the issue from the extractors of `http::access` (`ApiProject`, `ApiProjectManager`,
//! `ApiAlertRule`, `ApiIssue` and `ApiOrganizationManager`).

pub mod alert_rules;
pub mod deploys;
pub mod device_authorizations;
pub mod device_tokens;
pub mod discarded_groups;
pub mod events;
pub mod issues;
pub mod me;
pub mod projects;
pub mod releases;
pub mod source_maps;

use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::services::page::BAD_CURSOR;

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

/// A JSON answer with a status.
pub fn json_with_status(status: StatusCode, body: serde_json::Value) -> Response {
    Json(body).into_response().with_status(status)
}

/// `{"data": ...}`.
pub fn data(value: impl serde::Serialize) -> laravel::Result<Response> {
    Ok(Json(json!({ "data": serde_json::to_value(value)? })).into_response())
}
