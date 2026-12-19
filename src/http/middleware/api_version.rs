//! The `Mothtrap-Version` header of the REST API. A client reads the server version from each
//! answer, and from an error too, so it can tell an old server from a missing record.

use laravel::http::header::HeaderValue;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::services::instance_status;

pub const VERSION_HEADER: &str = "mothtrap-version";

/// Adds `Mothtrap-Version: <server version>` to each answer of the `/api/v1` group. It runs first
/// in the group, so the 401, 403, 404, 422 and 429 answers get it too.
#[middleware]
pub async fn add_version_header(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;

    if let Ok(value) = HeaderValue::from_str(&instance_status::version()) {
        response.headers_mut().insert(VERSION_HEADER, value);
    }

    response
}
