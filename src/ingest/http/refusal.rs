//! The refusals that the Sentry and the Rollbar routes share.
//!
//! - The failure limit of an address: `refused()` adds each `BadKey` and
//!   each `Unchecked` refusal to the failure limiter. Over the limit, the
//!   address gets 429. Thus one client with no valid key cannot send
//!   costly bodies that are not valid in a loop.
//! - The `rate_limited` metric: it adds one for each 429 answer of the
//!   ingest. Only `rate_limited()` adds to it.

use axum::body::Body;
use axum::response::{IntoResponse, Response};

use crate::ingest::AppState;
use crate::ingest::http::body;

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
    /// The request has no valid key. `refused()` adds it to the failure
    /// limit of the client address.
    BadKey(Response),
    /// A request that is not valid before the key check, for example a
    /// body that does not decode. `refused()` adds it to the failure limit
    /// of the client address, as a `BadKey`.
    Unchecked(Response),
    /// Any other refusal: a body that is not valid after the key check, or
    /// a server that is busy. It does not change the failure limit.
    Other(Response),
}

impl Refusal {
    /// A refusal of a request that is not valid. `checked` tells if the
    /// key check passed before.
    pub(crate) fn invalid(checked: bool, response: Response) -> Refusal {
        if checked {
            Refusal::Other(response)
        } else {
            Refusal::Unchecked(response)
        }
    }

    /// Adds the refusal to the failure limit of the address when it
    /// counts. Returns the seconds to wait when the address is over its
    /// limit.
    fn charge(&self, state: &AppState, address: &str) -> Option<u64> {
        match self {
            Refusal::BadKey(_) | Refusal::Unchecked(_) => state.failures().fail(address, state.now()).err(),
            Refusal::Other(_) => None,
        }
    }
}

/// The answer of the refusal. It does not change the failure limit.
impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::BadKey(response) | Refusal::Unchecked(response) | Refusal::Other(response) => response,
        }
    }
}

/// Counts a 429 answer in the `rate_limited` metric and returns it.
pub(crate) fn rate_limited(state: &AppState, response: Response) -> Response {
    state.metrics().rate_limited.add(1, &state.now());
    response
}

/// The 429 answer for an address over its failure limit.
fn blocked(state: &AppState, answers: &Answers, retry_after: u64) -> Response {
    rate_limited(state, (answers.blocked)(retry_after))
}

/// Adds a `BadKey` or an `Unchecked` refusal to the failure limit of the
/// client address. Over the limit of the address, the answer is 429 in
/// place of the refusal.
pub(crate) fn refused(state: &AppState, answers: &Answers, address: &str, refusal: Refusal) -> Response {
    refused_sized(state, answers, address, refusal, false)
}

/// `refused()` for a body that the handler discarded. A body over the
/// limit of the route (`too_large`) gets 413, also when the address is
/// over its failure limit. The refusal still counts in the failure limit.
pub(crate) fn refused_sized(
    state: &AppState,
    answers: &Answers,
    address: &str,
    refusal: Refusal,
    too_large: bool,
) -> Response {
    let wait = refusal.charge(state, address);
    if too_large {
        return (answers.too_large)();
    }
    match wait {
        Some(retry_after) => blocked(state, answers, retry_after),
        None => refusal.into_response(),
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
    let too_large = body::drain(body, state.body_timeout()).await > limit;
    refused_sized(state, answers, address, refusal, too_large)
}

/// A 429 before the body is read: a full spool, or a key or a project over its rate limit. The
/// handler discards the body with no decode. A body over the limit of the route gets 413, as for
/// the other early answers.
pub(crate) async fn full_unread(
    state: &AppState,
    answers: &Answers,
    body: Body,
    limit: usize,
    answer: Response,
) -> Response {
    if body::drain(body, state.body_timeout()).await > limit {
        return (answers.too_large)();
    }
    rate_limited(state, answer)
}

/// The check of the failure limit before the body is read, for a request
/// with no key before the body. It gives the body back when the address is
/// not over its limit. Over the limit, the handler discards the body with no
/// decode. A body over the limit of the route gets 413, else the answer is
/// 429.
pub(crate) async fn blocked_unread(
    state: &AppState,
    answers: &Answers,
    address: &str,
    body: Body,
    limit: usize,
) -> Result<Body, Response> {
    let Some(retry_after) = state.failures().blocked(address, state.now()) else {
        return Ok(body);
    };
    if body::drain(body, state.body_timeout()).await > limit {
        return Err((answers.too_large)());
    }
    Err(blocked(state, answers, retry_after))
}
