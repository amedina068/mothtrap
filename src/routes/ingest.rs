use laravel::http::Method;
use laravel::http::middleware::{LimitBody, LimitUploads, Timeout};
use laravel::prelude::*;

use crate::http::handlers::ingest;
use crate::ingest::http::cors::IngestCors;
use crate::ingest::http::deprecation::legacy_deprecation;

/// The routes of the SDKs, with no session, no CSRF and no Inertia. The handlers read the body as
/// a stream with their own limits, so the framework body limits are off. The Sentry and Rollbar
/// paths end with `/`, as the SDKs send them. The v1 path works with and with no end slash.
pub fn routes(route: &mut Router) {
    // v0.4.0 deprecates the Sentry and Rollbar routes. `legacy_deprecation` runs before the CORS
    // middleware, so each answer gets the deprecation headers, also the preflight.
    route
        .middleware((
            legacy_deprecation,
            IngestCors,
            LimitBody::none(),
            LimitUploads::none(),
            Timeout::none(),
        ))
        .group(|route| {
            let methods = [Method::POST, Method::OPTIONS];
            route.on(&methods, "/api/{project_id}/envelope/", ingest::envelope);
            route.on(&methods, "/api/{project_id}/store/", ingest::store);
            route.on(&methods, "/api/1/item/", ingest::item);
        });

    route
        .middleware((IngestCors, LimitBody::none(), LimitUploads::none(), Timeout::none()))
        .group(|route| {
            // The protocol v1 (`docs/ingest-v1.md`). The route takes each method: `IngestCors`
            // answers `OPTIONS`, and the handler answers a method other than `POST` with `405`.
            route.any("/api/ingest/v1/batch", ingest::batch);
            route.any("/api/ingest/{version}/batch", ingest::unknown_version);

            // The Rollbar batch route and the deploy route get the 404 of the ingest, not a page
            // of the app. The router matches a path with no end slash to the route with the
            // slash, and the handlers answer that path with the same 404.
            route.any("/api/1/items/", ingest::not_found);
            route.any("/api/1/deploy/", ingest::not_found);
        });

    route.get("/healthz", ingest::health);
    // The v0.2.0 image served the health route of the ingest at this path (NGINX). The docs and
    // the monitors of operators use it.
    route.get("/ingest/healthz", ingest::health);
}
