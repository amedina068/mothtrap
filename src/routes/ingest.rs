use laravel::http::middleware::{LimitBody, LimitUploads, Timeout};
use laravel::prelude::*;

use crate::http::handlers::ingest;
use crate::ingest::http::cors::IngestCors;

/// The routes of the SDKs, with no session, no CSRF and no Inertia. The handlers read the body as
/// a stream with their own limits, so the framework body limits are off. The v1 path works with
/// and with no end slash.
pub fn routes(route: &mut Router) {
    route
        .middleware((IngestCors, LimitBody::none(), LimitUploads::none(), Timeout::none()))
        .group(|route| {
            // The protocol v1 (`docs/ingest-v1.md`). The route takes each method: `IngestCors`
            // answers `OPTIONS`, and the handler answers a method other than `POST` with `405`.
            route.any("/api/ingest/v1/batch", ingest::batch);
            route.any("/api/ingest/{version}/batch", ingest::unknown_version);
        });

    route.get("/healthz", ingest::health);
    // The v0.2.0 image served the health route of the ingest at this path (NGINX). The docs and
    // the monitors of operators use it.
    route.get("/ingest/healthz", ingest::health);
}
