//! The refusals that the Sentry and the Rollbar routes share. Each 429
//! answer of the ingest counts in the `rate_limited` metric, and only
//! `rate_limited()` adds to that metric.

use axum::body::Body;
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::http::body;

/// The seconds that an SDK waits after a 429 for a full spool.
pub(crate) const SPOOL_FULL_RETRY: u64 = 10;
/// The seconds that an SDK waits after a 429 when no decode slot is free.
pub(crate) const BUSY_RETRY: u64 = 1;
/// The failure limiter key for a request with no client address.
pub(crate) const UNKNOWN_ADDRESS: &str = "unknown";

/// The answers of one protocol that a refusal needs.
pub(crate) struct Answers {
    /// The answer for a body over the limit of the route (413).
    pub too_large: fn() -> Response,
    /// The answer for a blocked address (429), with the seconds to wait.
    pub blocked: fn(u64) -> Response,
}

/// A refusal of a request.
pub(crate) enum Refusal {
    /// The request has no valid key. `refused()` counts it toward the
    /// failure limit of the client address.
    Counted(Response),
    /// Any other refusal. It does not count toward the failure limit.
    Uncounted(Response),
}

/// The answer of the refusal, with no count.
impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::Counted(response) | Refusal::Uncounted(response) => response,
        }
    }
}

/// Counts a 429 answer in the `rate_limited` metric and returns it.
pub(crate) fn rate_limited(state: &AppState, response: Response) -> Response {
    state.metrics().rate_limited.add(1, &state.now());
    response
}

/// The 429 answer for an address over its failure limit.
pub(crate) fn blocked(state: &AppState, answers: &Answers, retry_after: u64) -> Response {
    rate_limited(state, (answers.blocked)(retry_after))
}

/// Counts a counted refusal for the client address. Over the limit of the
/// address, the answer is 429 in place of the refusal.
pub(crate) fn refused(
    state: &AppState,
    answers: &Answers,
    address: &str,
    refusal: Refusal,
) -> Response {
    match refusal {
        Refusal::Counted(response) => match state.failures().fail(address, state.now()) {
            Ok(()) => response,
            Err(retry_after) => blocked(state, answers, retry_after),
        },
        Refusal::Uncounted(response) => response,
    }
}

/// The early answer before the body is read. The handler discards the body
/// with no decode, so that NGINX does not answer 502. A body over the
/// limit of the route gets 413, as before the key check.
pub(crate) async fn refuse_unread(
    state: &AppState,
    answers: &Answers,
    address: &str,
    body: Body,
    limit: usize,
    refusal: Refusal,
) -> Response {
    if body::drain(body).await > limit {
        return (answers.too_large)();
    }
    refused(state, answers, address, refusal)
}
