//! The ingest routes of the SDKs. The protocol work is in `crate::ingest::http`.
//!
//! The handlers take the raw request, not the `Request` extractor: the extractor reads and
//! parses a JSON or form body, and the ingest reads the body as a stream with its own limits.

use axum::extract::Request as RawRequest;
use laravel::prelude::*;

use crate::ingest::http::{batch as v1, health};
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

/// `GET /healthz`: the health of the database and of the ingest.
pub async fn health(ingest: Inject<Ingest>, request: RawRequest) -> Response {
    let request = Request::from_http(request);
    let (status, body) = health::report(ingest.state(), request.ip()).await;
    (status, Json(body)).into_response()
}
