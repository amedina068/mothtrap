//! The token auth of the REST API and the MCP servers, as `auth:sanctum` with a stored token in
//! the PHP app.
//!
//! The token comes only from the `Authorization: Bearer` header. A session cookie alone gets 401.
//! The middleware reads the token row and its user one time and puts both in the request, so the
//! ability checks and the handlers read the same row.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::http::header::WWW_AUTHENTICATE;
use laravel::http::middleware::Throttle;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::services::api_tokens::{self, ApiToken};

/// The body of each 401 of the API and of the MCP routes.
pub const UNAUTHENTICATED: &str = "Unauthenticated.";

/// The 401 answer: always JSON, as the PHP app renders `api/*` and the MCP clients ask for JSON.
pub fn unauthenticated() -> Response {
    Json(json!({ "message": UNAUTHENTICATED }))
        .into_response()
        .with_status(StatusCode::UNAUTHORIZED)
}

/// Lets through only a request with a valid stored token.
#[middleware]
pub async fn authenticate_token(mut request: Request, next: Next) -> laravel::Result<Response> {
    let Some(token) = bearer(&request).await? else {
        return Ok(unauthenticated());
    };

    request.extensions_mut().insert(token);

    Ok(next.run(request).await)
}

/// Like `authenticate_token`, and a 401 also gets the `WWW-Authenticate` header of `laravel/mcp`.
#[middleware]
pub async fn authenticate_mcp_token(mut request: Request, next: Next) -> laravel::Result<Response> {
    let Some(token) = bearer(&request).await? else {
        return Ok(unauthenticated().with_header(WWW_AUTHENTICATE, "Bearer realm=\"mcp\", error=\"invalid_token\""));
    };

    request.extensions_mut().insert(token);

    Ok(next.run(request).await)
}

async fn bearer(request: &Request) -> laravel::Result<Option<ApiToken>> {
    match request.bearer_token() {
        Some(value) => api_tokens::authenticate(value).await,
        None => Ok(None),
    }
}

/// Answers 403 when the token does not have the ability of the route.
#[middleware]
pub async fn ensure_token_ability(request: Request, next: Next, ability: &'static str) -> laravel::Result<Response> {
    let allowed = request
        .extension::<ApiToken>()
        .is_some_and(|token| token.allows(ability));

    if !allowed {
        let body = json!({ "message": format!("This token does not have the {ability} ability.") });

        return Ok(Json(body).into_response().with_status(StatusCode::FORBIDDEN));
    }

    Ok(next.run(request).await)
}

/// The rate limit of a token route, keyed by the user of the token, as `throttle:api` and
/// `throttle:120,1` in the PHP app. Each bucket has its own counter.
#[middleware]
pub async fn throttle_token(
    request: Request,
    next: Next,
    per_minute: u32,
    bucket: &'static str,
) -> laravel::Result<Response> {
    let key = request
        .extension::<ApiToken>()
        .map(|token| format!("user:{}", token.user.id));
    let throttle = Throttle::per_minute(per_minute.max(1)).bucket(bucket);

    match key {
        Some(key) => throttle.by(key).handle(request, next).await,
        None => throttle.handle(request, next).await,
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ApiToken {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Response> {
        parts.extensions.get::<Self>().cloned().ok_or_else(unauthenticated)
    }
}
