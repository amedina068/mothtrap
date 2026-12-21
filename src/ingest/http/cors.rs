//! The CORS answers of the ingest routes. The browser SDKs send events from other origins.
//!
//! The `cors` config section of the app does not cover the ingest routes (`src/config/cors.rs`),
//! so this middleware gives the answers of the routes of the protocol v1 (`/api/ingest/...`). A
//! preflight gets 204 with the fixed lists of `docs/ingest-v1.md`, section 4. A preflight of the
//! batch path with a `key` in the query goes to the handler (`batch::preflight`), because a
//! browser key can have a list of allowed origins.
//!
//! Each other answer gets `Access-Control-Allow-Origin: *` and the headers that an SDK can read.
//! An answer that already has `Access-Control-Allow-Origin` (the allowed origin of a browser key)
//! keeps it. No answer has `Access-Control-Allow-Credentials`.

use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use laravel::http::{Middleware, Next, Request, Response};

/// The headers that a browser can send to the v1 endpoint (`docs/ingest-v1.md`, section 4).
pub const V1_ALLOW_HEADERS: &str =
    "authorization, content-type, content-encoding, mothtrap-protocol, rustybar-protocol";
/// The headers that a browser SDK can read in an answer of the v1 endpoint.
pub const V1_EXPOSE_HEADERS: &str = "retry-after, ratelimit-limit, ratelimit-remaining, ratelimit-reset, mothtrap-rate-limits, mothtrap-protocol, rustybar-rate-limits, rustybar-protocol, deprecation, sunset";

/// Answers the CORS preflight, and adds the CORS headers to each answer of the ingest routes.
#[derive(Debug, Clone, Copy, Default)]
pub struct IngestCors;

impl Middleware for IngestCors {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        Ok(v1(request, next).await)
    }
}

/// The path of the v1 batch route, with and with no end slash.
const V1_BATCH_PATHS: [&str; 2] = ["/api/ingest/v1/batch", "/api/ingest/v1/batch/"];

/// The headers of a v1 preflight answer. `allow_origin` is `*`, or the allowed origin of a browser
/// key. An echoed origin also gets `Vary: Origin`.
pub fn preflight_headers(headers: &mut HeaderMap, allow_origin: HeaderValue) {
    if allow_origin != "*" {
        headers.insert("vary", HeaderValue::from_static("Origin"));
    }
    headers.insert("access-control-allow-origin", allow_origin);
    headers.insert(
        "access-control-allow-methods",
        HeaderValue::from_static("POST, OPTIONS"),
    );
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static(V1_ALLOW_HEADERS),
    );
    headers.insert("access-control-max-age", HeaderValue::from_static("3600"));
}

/// True when the query has a `key` parameter.
fn has_query_key(request: &Request) -> bool {
    form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()).any(|(name, _)| name == "key")
}

/// The CORS answers of the v1 routes. `Access-Control-Allow-Origin` is `*`, except for a browser
/// key with a list of allowed origins: then the handler sets the allowed origin.
async fn v1(request: Request, next: Next) -> Response {
    if *request.method() == Method::OPTIONS {
        if V1_BATCH_PATHS.contains(&request.path()) && has_query_key(&request) {
            return next.run(request).await;
        }
        let mut response = axum::http::Response::new(axum::body::Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        preflight_headers(response.headers_mut(), HeaderValue::from_static("*"));
        return Response::from_http(response);
    }
    let mut response = next.run(request).await.into_http();
    let headers = response.headers_mut();
    if !headers.contains_key("access-control-allow-origin") {
        headers.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    }
    headers.insert(
        "access-control-expose-headers",
        HeaderValue::from_static(V1_EXPOSE_HEADERS),
    );
    Response::from_http(response)
}
