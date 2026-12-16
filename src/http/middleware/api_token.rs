//! The token auth of the REST API and the MCP servers, as `auth:sanctum` with a stored token in
//! the PHP app.
//!
//! The token comes only from the `Authorization: Bearer` header. A session cookie alone gets 401.
//! The middleware reads the token row and its user one time and puts both in the request, so the
//! ability checks and the handlers read the same row.
//!
//! A client address that sends `TOKEN_FAILURES` tokens that are not valid gets 429 for each request
//! with a token until the minute ends. The check comes before the token lookup, so a blocked
//! address cannot try more tokens.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::http::header::WWW_AUTHENTICATE;
use laravel::http::middleware::Throttle;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;

use crate::services::api_tokens::{self, ApiToken};

/// The body of each 401 of the API and of the MCP routes.
pub const UNAUTHENTICATED: &str = "Unauthenticated.";

/// The tokens that are not valid that one client address can send each minute. The ingest has the
/// same limit for the keys that are not valid.
pub const TOKEN_FAILURES: Limit = Limit::per_minute(60);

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

/// The token of the `Authorization: Bearer` header. A token that is not valid counts in the
/// failure limit of the client address. Over the limit, the answer is 429 with no token lookup.
async fn bearer(request: &Request) -> laravel::Result<Option<ApiToken>> {
    let Some(value) = request.bearer_token() else {
        return Ok(None);
    };
    let key = format!("api-token-failures:{}", request.ip());

    rate_limit::check(&key, TOKEN_FAILURES).await??;

    let token = api_tokens::authenticate(value).await?;
    if token.is_none() {
        rate_limit::hit(&key, TOKEN_FAILURES).await?;
    }

    Ok(token)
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
