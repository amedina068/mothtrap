//! The ingest routes of the SDKs. The protocol work is in `crate::ingest::http`.
//!
//! The handlers take the raw request, not the `Request` extractor: the extractor reads and
//! parses a JSON or form body, and the ingest reads the body as a stream with its own limits.

use axum::extract::Request as RawRequest;
use laravel::prelude::*;

use crate::ingest::http::{batch as v1, health, rollbar, sentry};
use crate::ingest::{Ingest, client_ip};

/// `POST /api/ingest/v1/batch`: a batch of the ingest protocol v1. The route takes each method,
/// so that a method other than `POST` gets the `405` answer of the protocol.
pub async fn batch(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    let request = Request::from_http(request);
    let ip = client_ip(request.ip());
    Response::from_http(v1::batch(ingest.state(), request.into_http(), ip).await)
}

/// `/api/ingest/{version}/batch` with a version that this server does not know: `404
/// unknown_version`.
pub async fn unknown_version(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    let request = Request::from_http(request);
    let ip = client_ip(request.ip());
    Response::from_http(v1::unknown_version(ingest.state(), request.into_http(), ip).await)
}

/// `POST /api/{project_id}/envelope/`: a Sentry envelope.
pub async fn envelope(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    if !sent_path(&request).ends_with('/') {
        return not_found().await;
    }
    let request = Request::from_http(request);
    let ip = client_ip(request.ip());
    Response::from_http(sentry::envelope(ingest.state(), request.into_http(), ip).await)
}

/// `POST /api/{project_id}/store/`: one Sentry event.
pub async fn store(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    if !sent_path(&request).ends_with('/') {
        return not_found().await;
    }
    let request = Request::from_http(request);
    let ip = client_ip(request.ip());
    Response::from_http(sentry::store(ingest.state(), request.into_http(), ip).await)
}

/// `POST /api/1/item/`: one Rollbar item.
pub async fn item(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    if !sent_path(&request).ends_with('/') {
        return not_found().await;
    }
    let request = Request::from_http(request);
    let ip = client_ip(request.ip());
    Response::from_http(rollbar::item(ingest.state(), request.into_http(), ip).await)
}

/// `GET /healthz`: the health of the database and of the ingest.
pub async fn health(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    let request = Request::from_http(request);
    let (status, body) = health::report(ingest.state(), request.ip()).await;
    (status, Json(body)).into_response()
}

/// The path that the client sent. The router removes an end slash before it matches a route.
fn sent_path(request: &RawRequest) -> &str {
    request
        .extensions()
        .get::<axum::extract::OriginalUri>()
        .map_or_else(|| request.uri().path(), |original| original.0.path())
}

/// The 404 of a path that looks like an ingest route: `{"error": "not_found"}`.
pub async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "not_found" }))).into_response()
}
