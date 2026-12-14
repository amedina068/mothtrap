//! The CORS answers of the ingest routes. The browser SDKs send events from other origins.
//!
//! The `cors` config section of the app does not cover the ingest routes (`src/config/cors.rs`),
//! so this middleware gives their answers: a preflight gets 200 with the allowed methods and
//! headers, and each other answer gets `Access-Control-Allow-Origin: *` and the headers that an
//! SDK can read.

use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use laravel::http::{Middleware, Next, Request, Response};

/// The headers that the browser SDKs send. The preflight answer allows them when the browser
/// does not name its headers.
pub const ALLOW_HEADERS: &str = "x-sentry-auth, x-requested-with, x-forwarded-for, origin, referer, accept, content-type, content-encoding, authentication, authorization, sentry-trace, baggage, x-rollbar-access-token";
/// The headers that a browser SDK can read in an answer.
pub const EXPOSE_HEADERS: &str = "x-sentry-error, x-sentry-rate-limits, retry-after, x-rate-limit-limit, x-rate-limit-remaining, x-rate-limit-reset, x-rate-limit-remaining-seconds";

/// Answers the CORS preflight, and adds the CORS headers to each answer of the ingest routes.
#[derive(Debug, Clone, Copy, Default)]
pub struct IngestCors;

impl Middleware for IngestCors {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if *request.method() == Method::OPTIONS {
            let allow = request
                .headers()
                .get("access-control-request-headers")
                .cloned()
                .unwrap_or(HeaderValue::from_static(ALLOW_HEADERS));
            let mut response = axum::http::Response::new(axum::body::Body::empty());
            *response.status_mut() = StatusCode::OK;
            let headers = response.headers_mut();
            headers.insert(
                "access-control-allow-methods",
                HeaderValue::from_static("POST, OPTIONS"),
            );
            headers.insert("access-control-allow-headers", allow);
            headers.insert("access-control-max-age", HeaderValue::from_static("3600"));
            add_cors(headers);
            return Ok(Response::from_http(response));
        }
        let mut response = next.run(request).await.into_http();
        add_cors(response.headers_mut());
        Ok(Response::from_http(response))
    }
}

fn add_cors(headers: &mut HeaderMap) {
    headers.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    headers.insert(
        "access-control-expose-headers",
        HeaderValue::from_static(EXPOSE_HEADERS),
    );
}
