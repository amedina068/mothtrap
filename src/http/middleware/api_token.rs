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
//!
//! The failure limit and the route limits count in the memory of the process
//! (`services::local_rate_limit`), so a request writes no rate limit row to the database.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::http::header::{HeaderValue, WWW_AUTHENTICATE};
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::services::api_tokens::{self, ApiToken};
use crate::services::local_rate_limit::{LocalLimit, LocalRateLimits};

/// The body of each 401 of the API and of the MCP routes.
pub const UNAUTHENTICATED: &str = "Unauthenticated.";

/// The tokens that are not valid that one client address can send each minute. The ingest has the
/// same limit for the keys that are not valid.
pub const TOKEN_FAILURES: LocalLimit = LocalLimit::per_minute(60);

/// The 401 answer: always JSON, as the PHP app renders `api/*` and the MCP clients ask for JSON.
pub fn unauthenticated() -> Response {
    Json(json!({ "message": UNAUTHENTICATED }))
        .into_response()
        .with_status(StatusCode::UNAUTHORIZED)
}

/// Lets through only a request with a valid stored token.
#[middleware]
pub async fn authenticate_token(
    limits: Inject<LocalRateLimits>,
    mut request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let Some(token) = bearer(&limits, &request).await? else {
        return Ok(unauthenticated());
    };

    request.extensions_mut().insert(token);

    Ok(next.run(request).await)
}

/// Like `authenticate_token`, and a 401 also gets the `WWW-Authenticate` header of `laravel/mcp`.
#[middleware]
pub async fn authenticate_mcp_token(
    limits: Inject<LocalRateLimits>,
    mut request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let Some(token) = bearer(&limits, &request).await? else {
        return Ok(unauthenticated().with_header(WWW_AUTHENTICATE, "Bearer realm=\"mcp\", error=\"invalid_token\""));
    };

    request.extensions_mut().insert(token);

    Ok(next.run(request).await)
}

/// The token of the `Authorization: Bearer` header. A token that is not valid counts in the
/// failure limit of the client address. Over the limit, the answer is 429 with no token lookup.
async fn bearer(limits: &LocalRateLimits, request: &Request) -> laravel::Result<Option<ApiToken>> {
    let Some(value) = request.bearer_token() else {
        return Ok(None);
    };
    let key = format!("api-token-failures:{}", request.ip_network());

    limits.check(&key, TOKEN_FAILURES)?;

    let token = api_tokens::authenticate(value).await?;
    if token.is_none() {
        limits.hit(&key, TOKEN_FAILURES);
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

/// Answers 403 when the token does not allow at least one product ability, for example an
/// `instance_admin` token.
#[middleware]
pub async fn ensure_product_ability(request: Request, next: Next) -> laravel::Result<Response> {
    if !request.extension::<ApiToken>().is_some_and(ApiToken::is_product_token) {
        let body = json!({ "message": "This token does not have a product ability." });

        return Ok(Json(body).into_response().with_status(StatusCode::FORBIDDEN));
    }

    Ok(next.run(request).await)
}

/// The rate limit of a token route, keyed by the user of the token, as `throttle:api` and
/// `throttle:120,1` in the PHP app. Each bucket has its own counter. Each answer has the
/// `X-RateLimit-Limit` and `X-RateLimit-Remaining` headers, as from `Throttle`. A request with no
/// token, for example a delivery of the GitHub webhook, counts by its client address.
#[middleware]
pub async fn throttle_token(
    limits: Inject<LocalRateLimits>,
    request: Request,
    next: Next,
    per_minute: u32,
    bucket: &'static str,
) -> laravel::Result<Response> {
    let client = match request.extension::<ApiToken>() {
        Some(token) => format!("user:{}", token.user.id),
        None => format!("ip:{}", request.ip_network()),
    };
    let quota = limits.attempt(&format!("{bucket}|{client}"), LocalLimit::per_minute(per_minute))?;

    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert("x-ratelimit-limit", HeaderValue::from(quota.limit));
    headers.insert("x-ratelimit-remaining", HeaderValue::from(quota.remaining));

    Ok(response)
}

impl<S: Send + Sync> FromRequestParts<S> for ApiToken {
    type Rejection = Response;

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Response> {
        parts.extensions.get::<Self>().cloned().ok_or_else(unauthenticated)
    }
}
