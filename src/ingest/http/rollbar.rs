//! The Rollbar route: `POST /api/1/item/`.
//!
//! The answers follow <https://docs.rollbar.com/reference/create-item>:
//!
//! - 200 `{"err": 0, "result": {"id": null, "uuid": "..."}}`
//! - an error `{"err": 1, "message": "..."}` with 400 (the body is not
//!   valid), 401 (no access token, or not the form of a token), 403 (the
//!   token is not valid, is disabled, or has the wrong scope), 413 (larger
//!   than 1 MiB), 422 (no `data` object), or 429 (over the rate limit, with
//!   the `X-Rate-Limit-*` headers).
//!
//! The handler checks a token of the `X-Rollbar-Access-Token` header before
//! it decodes the body. A token in the body (`access_token`) needs the
//! decode first. The decode runs on the blocking threads
//! (`AppState::decode`).
//!
//! A full spool gets 429 before the handler reads or decodes the body. With
//! a token in the header, the check also covers the share of the project.
//!
//! An unknown `Content-Encoding` or too many codings get 400 before the
//! handler reads the body.

use std::fmt::Display;
use std::sync::Arc;

use crate::ingest::store::KeyRow;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use ingest_core::limits::http;
use ingest_core::model::{Endpoint, Protocol};
use ingest_core::normalize;
use serde_json::{Map, Value, json};

use crate::ingest::http::body::{self, BodyError};
use crate::ingest::http::refusal::{
    Answers, BUSY_RETRY, Refusal, SPOOL_FULL_RETRY, UNKNOWN_ADDRESS, blocked_unread, full_unread, rate_limited,
    refuse_unread, refused,
};
use crate::ingest::keys::Snapshot;
use crate::ingest::pipeline::spool::SpoolError;
use crate::ingest::pipeline::worker::{Meta, Source};
use crate::ingest::{AppState, DecodeError};

/// The platforms that a `post_client_item` token accepts.
const CLIENT_PLATFORMS: [&str; 5] = ["browser", "android", "ios", "flash", "client"];
/// The Rollbar answers of the shared refusals.
const ANSWERS: Answers = Answers {
    too_large,
    blocked: blocked_answer,
};

fn error(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "err": 1, "message": message }))).into_response()
}

fn too_large() -> Response {
    error(StatusCode::PAYLOAD_TOO_LARGE, "request entity too large")
}

fn body_error(problem: BodyError) -> Response {
    match problem {
        BodyError::TooLarge => too_large(),
        other => error(StatusCode::BAD_REQUEST, &other.to_string()),
    }
}

/// The answer when the handler cannot read the body. `Busy` counts as a 429.
fn read_error(state: &AppState, problem: BodyError) -> Response {
    match problem {
        BodyError::Timeout => error(StatusCode::REQUEST_TIMEOUT, "The request body did not arrive in time."),
        BodyError::Busy => rate_limited(
            state,
            retry_later(
                StatusCode::TOO_MANY_REQUESTS,
                "The server holds too many requests with no checked token. Send again later.",
                BUSY_RETRY,
            ),
        ),
        other => body_error(other),
    }
}

fn retry_later(status: StatusCode, message: &str, retry_after: u64) -> Response {
    let mut response = error(status, message);
    response
        .headers_mut()
        .insert("retry-after", HeaderValue::from(retry_after));
    response
}

/// The `X-Rate-Limit-*` headers and `Retry-After`. All of them give the
/// same wait: `retry_after` seconds.
fn rate_headers(response: &mut Response, limit: i64, remaining: u64, retry_after: u64, now: i64) {
    let headers = response.headers_mut();
    headers.insert("x-rate-limit-limit", HeaderValue::from(limit));
    headers.insert("x-rate-limit-remaining", HeaderValue::from(remaining));
    headers.insert("x-rate-limit-reset", HeaderValue::from(now + retry_after as i64));
    headers.insert("x-rate-limit-remaining-seconds", HeaderValue::from(retry_after));
    headers.insert("retry-after", HeaderValue::from(retry_after));
}

/// The 429 of a full spool, or of a project with its full share of the spool. `limit` is the
/// limit of the token for `X-Rate-Limit-Limit` (0 when the token is not known yet).
fn full_spool(problem: &SpoolError, limit: i64, now: i64) -> Option<Response> {
    let message = match problem {
        SpoolError::Full => "The server has too many items to write. Send again later.",
        SpoolError::ProjectFull => "The project has too many items that the server did not write. Send again later.",
        _ => return None,
    };
    let mut response = error(StatusCode::TOO_MANY_REQUESTS, message);
    rate_headers(&mut response, limit, 0, SPOOL_FULL_RETRY, now);
    Some(response)
}

/// The 503 answer when the ingest cannot write the item to the spool.
fn cannot_store(problem: &dyn Display) -> Response {
    tracing::error!(error = %problem, "The ingest cannot store the item.");
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "The server cannot store the item now. Send again later.",
    )
}

/// A Rollbar access token is 32 hex characters.
fn token_form(token: &str) -> bool {
    token.len() == 32 && token.chars().all(|c| c.is_ascii_hexdigit())
}

fn blocked_answer(retry_after: u64) -> Response {
    retry_later(
        StatusCode::TOO_MANY_REQUESTS,
        "This address sent too many requests with a token that is not valid.",
        retry_after,
    )
}

/// A refusal for a request with no valid token.
fn no_valid_token(status: StatusCode, message: &str) -> Refusal {
    Refusal::BadKey(error(status, message))
}

/// Finds an active Rollbar token. The answer is 401 when the token is not
/// in the form of a token, and 403 when the token is not valid.
fn check_token(snapshot: &Snapshot, token: Option<String>) -> Result<KeyRow, Refusal> {
    let Some(token) = token else {
        return Err(no_valid_token(
            StatusCode::UNAUTHORIZED,
            "The access token is missing. Send the X-Rollbar-Access-Token header.",
        ));
    };
    if !token_form(&token) {
        return Err(no_valid_token(
            StatusCode::UNAUTHORIZED,
            "The access token is not in the form of a Rollbar access token.",
        ));
    }
    let Some(key) = snapshot
        .keys
        .get(&token.to_ascii_lowercase())
        .filter(|key| key.kind == "rollbar")
    else {
        return Err(no_valid_token(StatusCode::FORBIDDEN, "The access token is not valid."));
    };
    if !key.is_active {
        return Err(no_valid_token(StatusCode::FORBIDDEN, "The access token is disabled."));
    }
    Ok(key.clone())
}

/// Decodes the item and reads the JSON object. It runs on a blocking
/// thread.
fn prepare_item(headers: &HeaderMap, raw: Bytes, decoded: &mut u64) -> Result<(Bytes, Map<String, Value>), Response> {
    let data = body::decode(headers, raw, http::MAX_EVENT_BODY_BYTES, decoded).map_err(body_error)?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["payload"]))
        .map_err(body_error)?;
    match serde_json::from_slice::<Value>(&data) {
        Ok(Value::Object(item)) => Ok((data, item)),
        _ => Err(error(StatusCode::BAD_REQUEST, "The request body is not a JSON object.")),
    }
}

/// `POST /api/1/item/`
pub async fn item(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, mut body) = request.into_parts();
    let limit = http::MAX_EVENT_BODY_BYTES;
    let snapshot: Arc<Snapshot> = state.keys().snapshot();

    // A token in the header is checked before the body is read.
    let header_token = parts
        .headers
        .get("x-rollbar-access-token")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let early = match header_token {
        Some(token) => match check_token(&snapshot, Some(token)) {
            Ok(key) => Some(key),
            Err(refusal) => {
                return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
            }
        },
        None => {
            body = match blocked_unread(state, &ANSWERS, address, body, limit).await {
                Ok(body) => body,
                Err(response) => return response,
            };
            None
        }
    };
    // A full spool gets 429 before the read and the decode of the body.
    let room = match &early {
        Some(key) => state.spool().room(key.project_id),
        None if state.spool().is_full() => Err(SpoolError::Full),
        None => Ok(()),
    };
    if let Err(problem) = room {
        let token_limit = early.as_ref().and_then(|key| key.rate_limit_per_minute).unwrap_or(0);
        if let Some(answer) = full_spool(&problem, token_limit, state.now().timestamp()) {
            return full_unread(state, &ANSWERS, body, limit, answer).await;
        }
    }
    // An unknown coding or too many codings get 400 before the read.
    if let Err(problem) = body::check_encoding(&parts.headers) {
        let refusal = Refusal::Other(body_error(problem));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }
    // With no token in the header, the token is in the body. Until the token check, the body
    // holds bytes of the budget of the requests with no checked key.
    let timeout = state.body_timeout();
    let (raw, hold) = if early.is_some() {
        match body::read(body, limit, timeout).await {
            Ok(raw) => (raw, None),
            Err(problem) => return read_error(state, problem),
        }
    } else {
        match body::read_unverified(body, limit, timeout, state.unverified_budget()).await {
            Ok((raw, hold)) => (raw, Some(hold)),
            Err(problem) => return read_error(state, problem),
        }
    };
    let headers = parts.headers.clone();
    let (prepared, decoded) = match state
        .decode(move || {
            let mut decoded = 0;
            let prepared = prepare_item(&headers, raw, &mut decoded);
            (prepared, decoded)
        })
        .await
    {
        Ok(result) => result,
        Err(DecodeError::Busy) => {
            let response = retry_later(
                StatusCode::TOO_MANY_REQUESTS,
                "The server decodes too many requests. Send again later.",
                BUSY_RETRY,
            );
            return rate_limited(state, response);
        }
        Err(DecodeError::Failed) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The server cannot decode the request.",
            );
        }
    };
    state.metrics().decoded_bytes.add(decoded, &state.now());
    let (data, mut item) = match prepared {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };

    let key = match early {
        Some(key) => key,
        None => {
            let body_token = item.get("access_token").and_then(Value::as_str).map(str::to_string);
            let checked = check_token(&snapshot, body_token);
            drop(hold);
            match checked {
                Ok(key) => key,
                Err(refusal) => return refused(state, &ANSWERS, address, refusal),
            }
        }
    };

    let Some(Value::Object(data_object)) = item.get("data") else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "The item has no data object.");
    };
    if !data_object.get("body").is_some_and(Value::is_object) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "The item has no data.body object.");
    }
    if key.scope.as_deref() == Some("post_client_item") {
        let platform = data_object
            .get("platform")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !CLIENT_PLATFORMS.contains(&platform.as_str()) {
            return error(
                StatusCode::FORBIDDEN,
                "A post_client_item token accepts only the platforms browser, android, ios, flash and client.",
            );
        }
    }
    let given_uuid = data_object.get("uuid").and_then(Value::as_str).map(str::to_string);
    let event_id = given_uuid
        .as_deref()
        .and_then(normalize::uuid)
        .unwrap_or_else(super::random_event_id);
    let answer_uuid = given_uuid
        .filter(|uuid| normalize::uuid(uuid).is_some())
        .unwrap_or_else(|| event_id.clone());

    let now = state.now();
    let project_limit = state.project_limit(
        key.rate_limit_per_minute,
        snapshot.project(key.project_id).and_then(|p| p.rate_limit_per_minute),
    );
    if let Err(limited) = state.limiter().check(
        (key.id, key.rate_limit_per_minute),
        (key.project_id, project_limit),
        1,
        now,
    ) {
        let mut response = error(
            StatusCode::TOO_MANY_REQUESTS,
            "The access token is over its rate limit.",
        );
        rate_headers(
            &mut response,
            limited.limit,
            limited.remaining,
            limited.retry_after,
            now.timestamp(),
        );
        return rate_limited(state, response);
    }

    // The worker never stores the access token, so the spool does not keep
    // it either.
    let bytes = if item.remove("access_token").is_some() {
        match serde_json::to_vec(&item) {
            Ok(bytes) => bytes,
            Err(problem) => return cannot_store(&problem),
        }
    } else {
        data.to_vec()
    };
    let source = Source {
        protocol: Protocol::Rollbar,
        endpoint: Endpoint::Item,
        project_id: key.project_id,
        key_id: key.id,
    };
    let record = match Meta::new(&source, event_id, &now, client_ip).record(&bytes) {
        Ok(record) => record,
        Err(problem) => return cannot_store(&problem),
    };
    match state.spool().append(key.project_id, vec![record]).await {
        Ok(()) => {
            state.metrics().accepted.add(1, &now);
            state.keys().mark_used(key.id, now);
            axum::Json(json!({ "err": 0, "result": { "id": null, "uuid": answer_uuid } })).into_response()
        }
        Err(problem) => match full_spool(&problem, key.rate_limit_per_minute.unwrap_or(0), now.timestamp()) {
            Some(answer) => rate_limited(state, answer),
            None => cannot_store(&problem),
        },
    }
}
