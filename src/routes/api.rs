use laravel::prelude::*;

use laravel::http::middleware::LimitUploads;

use crate::actions::device_authorizations::{POLL_LIMIT, START_LIMIT};
use crate::http::handlers::api::{
    alert_rules, deploys, device_authorizations, device_tokens, discarded_groups, events, issues, me, projects,
    releases, source_maps,
};
use crate::http::middleware::{
    add_version_header, authenticate_token, ensure_product_ability, ensure_token_ability, throttle_token,
};
use crate::services::api_tokens::{
    ISSUES_DELETE, ISSUES_READ, ISSUES_WRITE, PROJECTS_READ, PROJECTS_WRITE, RELEASES_READ, RELEASES_WRITE,
};
use crate::services::source_maps::MAX_REQUEST_BYTES;

/// The REST API under `/api/v1`. Each route needs an API token
/// in the `Authorization: Bearer` header and one token ability, and the user may send
/// `MOTHTRAP_API_RATE_LIMIT` requests a minute (default 300). `/me` takes any product ability.
/// Each answer has the `Mothtrap-Version` header. The device login routes under `/v1/auth` need no
/// token.
///
/// The ingest routes `/api/{id}/envelope/`, `/api/{id}/store/` and `/api/1/item/` are in
/// `routes/ingest.rs`.
pub fn routes(route: &mut Router, rate_limit: u32) {
    // The device login of the client CLI (RFC 8628). These routes need no token. The limits count
    // by the client address.
    route.prefix("/v1/auth").middleware(add_version_header).group(|route| {
        route
            .post("/device", device_authorizations::store)
            .middleware(throttle_token(START_LIMIT, "device-start"));
        route
            .post("/token", device_tokens::store)
            .middleware(throttle_token(POLL_LIMIT, "device-poll"));
    });

    route
        .prefix("/v1")
        .middleware((
            add_version_header,
            authenticate_token,
            throttle_token(rate_limit, "api"),
        ))
        .group(|route| {
            route.get("/me", me::show).middleware(ensure_product_ability);

            route
                .get("/projects", projects::index)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .post("/projects", projects::store)
                .middleware(ensure_token_ability(PROJECTS_WRITE));
            route
                .get("/projects/{project}", projects::show)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .patch("/projects/{project}", projects::update)
                .middleware(ensure_token_ability(PROJECTS_WRITE));

            route
                .get("/projects/{project}/health", projects::health)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .get("/projects/{project}/members", projects::members)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .get("/projects/{project}/channels", projects::channels)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .get("/projects/{project}/alert-rules", alert_rules::index)
                .middleware(ensure_token_ability(PROJECTS_READ));
            route
                .post("/projects/{project}/alert-rules", alert_rules::store)
                .middleware(ensure_token_ability(PROJECTS_WRITE));
            route
                .patch("/projects/{project}/alert-rules/{rule}", alert_rules::update)
                .middleware(ensure_token_ability(PROJECTS_WRITE));
            route
                .delete("/projects/{project}/alert-rules/{rule}", alert_rules::destroy)
                .middleware(ensure_token_ability(PROJECTS_WRITE));

            route
                .get("/projects/{project}/issues", issues::index)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .get("/projects/{project}/discarded-groups", discarded_groups::index)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .delete(
                    "/projects/{project}/discarded-groups/{group}",
                    discarded_groups::destroy,
                )
                .middleware(ensure_token_ability(ISSUES_DELETE));
            route
                .get("/projects/{project}/events/{event}", events::show)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .get("/projects/{project}/releases", releases::index)
                .middleware(ensure_token_ability(RELEASES_READ));
            route
                .get("/projects/{project}/releases/{release}/deploys", releases::deploys)
                .middleware(ensure_token_ability(RELEASES_READ));
            // The router has one name for each segment: for this route, `{release}` is the version.
            route
                .post("/projects/{project}/releases/{release}/deploys", deploys::store)
                .middleware(ensure_token_ability(RELEASES_WRITE));
            route
                .get("/projects/{project}/releases/{release}/source-maps", source_maps::index)
                .middleware(ensure_token_ability(RELEASES_READ));
            route
                .get("/projects/{project}/source-maps", source_maps::index_with_no_release)
                .middleware(ensure_token_ability(RELEASES_READ));
            route
                .post("/projects/{project}/source-maps/missing", source_maps::missing)
                .middleware(ensure_token_ability(RELEASES_WRITE));
            route
                .post("/projects/{project}/source-maps", source_maps::store)
                .middleware((
                    ensure_token_ability(RELEASES_WRITE),
                    LimitUploads::bytes(MAX_REQUEST_BYTES),
                ));
            route
                .delete("/projects/{project}/source-maps/{source_map}", source_maps::destroy)
                .middleware(ensure_token_ability(RELEASES_WRITE));

            route
                .get("/issues/{issue}", issues::show)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .patch("/issues/{issue}", issues::update)
                .middleware(ensure_token_ability(ISSUES_WRITE));
            route
                .delete("/issues/{issue}", issues::destroy)
                .middleware(ensure_token_ability(ISSUES_DELETE));
            route
                .get("/issues/{issue}/events", issues::events)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .get("/issues/{issue}/comments", issues::comments)
                .middleware(ensure_token_ability(ISSUES_READ));
            route
                .post("/issues/{issue}/comments", issues::comment)
                .middleware(ensure_token_ability(ISSUES_WRITE));
        });
}
