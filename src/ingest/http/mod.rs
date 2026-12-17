//! The HTTP side of the ingest: the route of the protocol v1, the Sentry and Rollbar routes, the
//! body decode, the rate limits, the refusals, the CORS headers and the health route.

pub mod batch;
pub mod body;
pub mod cors;
pub mod deprecation;
pub mod except_ingest;
pub mod health;
pub mod ratelimit;
pub(crate) mod refusal;
pub mod rollbar;
pub mod sentry;

/// A new random event id: a lowercase UUID v4 with hyphens. The routes use it when the SDK sends
/// no valid id. It lives in the app, so `crates/ingest-core` needs no random source.
pub(crate) fn random_event_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
