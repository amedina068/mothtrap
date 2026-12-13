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

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use ingest_core::limits::http;
use ingest_core::model::{Endpoint, Protocol};
use ingest_core::normalize;
use ingest_db::KeyRow;
use serde_json::{Map, Value, json};

use crate::http::body::{self, BodyError};
use crate::http::keys::Snapshot;
use crate::http::sentry::UNKNOWN_ADDRESS;
use crate::pipeline::spool::SpoolError;
use crate::pipeline::worker::{Meta, Source};
use crate::{AppState, DecodeError, client_ip};

/// The platforms that a `post_client_item` token accepts.
const CLIENT_PLATFORMS: [&str; 5] = ["browser", "android", "ios", "flash", "client"];
/// The seconds that an SDK waits after a 429 for a full spool.
const SPOOL_FULL_RETRY: u64 = 10;
/// The seconds that an SDK waits after a 429 when no decode slot is free.
const BUSY_RETRY: u64 = 1;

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

fn retry_later(status: StatusCode, message: &str, retry_after: u64) -> Response {
    let mut response = error(status, message);
    response
        .headers_mut()
        .insert("retry-after", HeaderValue::from(retry_after));
    response
}

fn rate_headers(response: &mut Response, limit: i64, remaining: u64, reset_after: u64, now: i64) {
    let headers = response.headers_mut();
    headers.insert("x-rate-limit-limit", HeaderValue::from(limit));
    headers.insert("x-rate-limit-remaining", HeaderValue::from(remaining));
    headers.insert(
        "x-rate-limit-reset",
        HeaderValue::from(now + reset_after as i64),
    );
    headers.insert(
        "x-rate-limit-remaining-seconds",
        HeaderValue::from(reset_after),
    );
}

/// A Rollbar access token is 32 hex characters.
fn token_form(token: &str) -> bool {
    token.len() == 32 && token.chars().all(|c| c.is_ascii_hexdigit())
}

fn blocked(state: &AppState, retry_after: u64) -> Response {
    state.metrics().rate_limited.add(1, &state.now());
    retry_later(
        StatusCode::TOO_MANY_REQUESTS,
        "This address sent too many requests with a token that is not valid.",
        retry_after,
    )
}

/// Counts a request with no valid token for the client address. Over the
/// limit of the address, the answer is 429 in place of the refusal.
fn refused(state: &AppState, address: &str, refusal: Response) -> Response {
    match state.failures().fail(address, state.now()) {
        Ok(()) => refusal,
        Err(retry_after) => blocked(state, retry_after),
    }
}

/// The early answer before the body is read. The handler discards the body
/// with no decode, so that NGINX does not answer 502. A body over the limit
/// gets 413.
async fn refuse_unread(
    state: &AppState,
    address: &str,
    body: Body,
    limit: usize,
    refusal: Response,
) -> Response {
    if body::drain(body).await > limit {
        return too_large();
    }
    refused(state, address, refusal)
}

/// Finds an active Rollbar token. The answer is 401 when the token is not
/// in the form of a token, and 403 when the token is not valid.
fn check_token(snapshot: &Snapshot, token: Option<String>) -> Result<KeyRow, Response> {
    let Some(token) = token else {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "The access token is missing. Send the X-Rollbar-Access-Token header.",
        ));
    };
    if !token_form(&token) {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "The access token is not in the form of a Rollbar access token.",
        ));
    }
    let Some(key) = snapshot
        .keys
        .get(&token.to_ascii_lowercase())
        .filter(|key| key.kind == "rollbar")
    else {
        return Err(error(
            StatusCode::FORBIDDEN,
            "The access token is not valid.",
        ));
    };
    if !key.is_active {
        return Err(error(
            StatusCode::FORBIDDEN,
            "The access token is disabled.",
        ));
    }
    Ok(key.clone())
}

/// Decodes the item and reads the JSON object. It runs on a blocking
/// thread.
fn prepare_item(
    headers: &HeaderMap,
    raw: Bytes,
    decoded: &mut u64,
) -> Result<(Bytes, Map<String, Value>), Response> {
    let data =
        body::decode(headers, raw, http::MAX_EVENT_BODY_BYTES, decoded).map_err(body_error)?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["payload"]))
        .map_err(body_error)?;
    match serde_json::from_slice::<Value>(&data) {
        Ok(Value::Object(item)) => Ok((data, item)),
        _ => Err(error(
            StatusCode::BAD_REQUEST,
            "The request body is not a JSON object.",
        )),
    }
}

/// `POST /api/1/item/`
pub async fn item(State(state): State<AppState>, request: Request) -> Response {
    let client_ip = client_ip(&request);
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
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
            Err(refusal) => return refuse_unread(&state, address, body, limit, refusal).await,
        },
        None => {
            if let Some(retry_after) = state.failures().blocked(address, state.now()) {
                if body::drain(body).await > limit {
                    return too_large();
                }
                return blocked(&state, retry_after);
            }
            None
        }
    };
    let raw = match body::read(body, limit).await {
        Ok(raw) => raw,
        Err(problem) => return body_error(problem),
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
            state.metrics().rate_limited.add(1, &state.now());
            return retry_later(
                StatusCode::TOO_MANY_REQUESTS,
                "The server decodes too many requests. Send again later.",
                BUSY_RETRY,
            );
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
            let body_token = item
                .get("access_token")
                .and_then(Value::as_str)
                .map(str::to_string);
            match check_token(&snapshot, body_token) {
                Ok(key) => key,
                Err(refusal) => return refused(&state, address, refusal),
            }
        }
    };

    let Some(Value::Object(data_object)) = item.get("data") else {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The item has no data object.",
        );
    };
    if !data_object.get("body").is_some_and(Value::is_object) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The item has no data.body object.",
        );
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
    let given_uuid = data_object
        .get("uuid")
        .and_then(Value::as_str)
        .map(str::to_string);
    let event_id = given_uuid
        .as_deref()
        .and_then(normalize::uuid)
        .unwrap_or_else(normalize::random_uuid);
    let answer_uuid = given_uuid
        .filter(|uuid| normalize::uuid(uuid).is_some())
        .unwrap_or_else(|| event_id.clone());

    let now = state.now();
    let project_limit = state.project_limit(
        key.rate_limit_per_minute,
        snapshot
            .project(key.project_id)
            .and_then(|p| p.rate_limit_per_minute),
    );
    if let Err(limited) = state.limiter().check(
        (key.id, key.rate_limit_per_minute),
        (key.project_id, project_limit),
        1,
        now,
    ) {
        state.metrics().rate_limited.add(1, &now);
        let mut response = error(
            StatusCode::TOO_MANY_REQUESTS,
            "The access token is over its rate limit.",
        );
        rate_headers(
            &mut response,
            limited.limit,
            limited.remaining,
            limited.reset_after,
            now.timestamp(),
        );
        response
            .headers_mut()
            .insert("retry-after", HeaderValue::from(limited.retry_after));
        return response;
    }

    // The worker never stores the access token, so the spool does not keep
    // it either.
    let bytes = if item.remove("access_token").is_some() {
        serde_json::to_vec(&item).expect("a JSON object serializes")
    } else {
        data.to_vec()
    };
    let source = Source {
        protocol: Protocol::Rollbar,
        endpoint: Endpoint::Item,
        project_id: key.project_id,
        key_id: key.id,
    };
    let record = Meta::new(&source, event_id, &now, client_ip).record(&bytes);
    match state.spool().append(key.project_id, vec![record]).await {
        Ok(()) => {
            state.metrics().accepted.add(1, &now);
            state.keys().mark_used(key.id, now);
            axum::Json(json!({ "err": 0, "result": { "id": null, "uuid": answer_uuid } }))
                .into_response()
        }
        Err(problem @ (SpoolError::Full | SpoolError::ProjectFull)) => {
            state.metrics().rate_limited.add(1, &now);
            let message = if matches!(problem, SpoolError::Full) {
                "The server has too many items to write. Send again later."
            } else {
                "The project has too many items that the server did not write. Send again later."
            };
            let mut response = error(StatusCode::TOO_MANY_REQUESTS, message);
            let limit = key.rate_limit_per_minute.unwrap_or(0);
            rate_headers(&mut response, limit, 0, SPOOL_FULL_RETRY, now.timestamp());
            response
                .headers_mut()
                .insert("retry-after", HeaderValue::from(SPOOL_FULL_RETRY));
            response
        }
        Err(other) => {
            tracing::error!(error = %other, "The ingest cannot write to the spool.");
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "The server cannot store the item now. Send again later.",
            )
        }
    }
}
