use laravel::http::Method;
use laravel::http::middleware::{LimitBody, LimitUploads, Timeout};
use laravel::prelude::*;

use crate::http::handlers::ingest;
use crate::ingest::http::cors::IngestCors;

/// The routes of the Sentry and Rollbar SDKs, with no session, no CSRF and no Inertia. The
/// handlers read the body as a stream with their own limits, so the framework body limits are
/// off. The paths end with `/`, as the SDKs send them.
pub fn routes(route: &mut Router) {
    route
        .middleware((IngestCors, LimitBody::none(), LimitUploads::none(), Timeout::none()))
        .group(|route| {
            let methods = [Method::POST, Method::OPTIONS];
            route.on(&methods, "/api/{project_id}/envelope/", ingest::envelope);
            route.on(&methods, "/api/{project_id}/store/", ingest::store);
            route.on(&methods, "/api/1/item/", ingest::item);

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
