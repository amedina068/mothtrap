//! The HTTP side of the ingest: the Sentry and Rollbar routes, the body decode, the rate limits,
//! the refusals, the CORS headers and the health route.

pub mod body;
pub mod cors;
pub mod except_ingest;
pub mod health;
pub mod ratelimit;
pub(crate) mod refusal;
pub mod rollbar;
pub mod sentry;
