//! The Sentry routes: `POST /api/{project_id}/envelope/` and
//! `POST /api/{project_id}/store/`.
//!
//! The key comes from 3 sources: the `X-Sentry-Auth` header, the
//! `sentry_key` query parameter, and the `dsn` of the envelope header. When
//! two sources are present, they must match. With no source, or with a key
//! that is not active or that belongs to another project, the answer is 403.
//!
//! The order of the checks keeps the cost of a request with no valid key
//! small. Before the key check, each refusal counts in the failure limit of
//! the client address (`refusal::Refusal::Unchecked`). The checks:
//!
//! 1. The key of the header or the query. When it is not valid, the handler
//!    discards the body with no decode and answers 403.
//! 2. With no such key, the handler reads only the first 128 KiB of the
//!    body, decodes only the first line of the envelope (at most 64 KiB) and
//!    reads the key of the DSN. It reads the rest of the body after the key
//!    check. These first bytes come from the budget of the requests with no
//!    checked key (`body::read_prefix`).
//! 3. After the key check, the handler checks that the spool has room for
//!    the project, and that the key and the project have a token left in
//!    their rate limits. Else the answer is 429 before the handler reads or
//!    decodes the body. With the key only in the DSN, a full spool gets 429
//!    before the first bytes, and the other limits after them.
//! 4. The handler checks the `Content-Encoding` header before it reads the
//!    body. An unknown coding or too many codings get 400.
//! 5. The handler decodes and parses the full body on the blocking threads
//!    (`AppState::decode`).

use std::collections::HashMap;
use std::fmt::Display;
use std::io::Read;

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use bytes::Bytes;
use ingest_core::envelope::{self, EnvelopeError};
use ingest_core::limits::{MAX_EVENT_BYTES, http};
use ingest_core::model::{Endpoint, Protocol};
use ingest_core::normalize;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::ingest::http::body::{self, BodyError};
use crate::ingest::http::ratelimit::Limited;
use crate::ingest::http::refusal::{
    Answers, BUSY_RETRY, Refusal, SPOOL_FULL_RETRY, UNKNOWN_ADDRESS, blocked_unread, full_unread, rate_limited,
    refuse_unread, refused_sized,
};
use crate::ingest::pipeline::spool::SpoolError;
use crate::ingest::pipeline::worker::{Meta, Source};
use crate::ingest::{AppState, DecodeError};

/// The Sentry answers of the shared refusals.
const ANSWERS: Answers = Answers {
    too_large,
    blocked: blocked_answer,
};

/// A Sentry error answer: `{"detail": "..."}` and the `X-Sentry-Error`
/// header.
fn error(status: StatusCode, detail: &str) -> Response {
    let mut response = (status, axum::Json(json!({ "detail": detail }))).into_response();
    if let Ok(value) = HeaderValue::from_str(detail) {
        response.headers_mut().insert("x-sentry-error", value);
    }
    response
}

fn body_error(problem: &BodyError) -> Response {
    match problem {
        BodyError::TooLarge => too_large(),
        other => error(StatusCode::BAD_REQUEST, &other.to_string()),
    }
}

fn too_large() -> Response {
    error(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large.")
}

/// Checks the `Content-Encoding` from the headers, before the handler reads the body. The answer
/// is the same as for a coding error of the decode. `checked` tells if the key check passed.
fn check_encoding(headers: &HeaderMap, checked: bool) -> Result<(), Refusal> {
    body::check_encoding(headers).map_err(|problem| Refusal::invalid(checked, body_error(&problem)))
}

/// The answer when the handler cannot read a body before the key check. It counts in the failure
/// limit of the address, except `Busy`: then the server is full, not the request wrong.
fn unchecked_read_error(state: &AppState, address: &str, problem: &BodyError) -> Response {
    let response = read_error(state, problem);
    if *problem == BodyError::Busy {
        return response;
    }
    let too_large = *problem == BodyError::TooLarge;
    refused_sized(state, &ANSWERS, address, Refusal::Unchecked(response), too_large)
}

/// The answer when the handler cannot read the body. `Busy` counts as a 429.
fn read_error(state: &AppState, problem: &BodyError) -> Response {
    match problem {
        BodyError::Timeout => error(StatusCode::REQUEST_TIMEOUT, "The request body did not arrive in time."),
        BodyError::Busy => rate_limited(
            state,
            too_many(
                BUSY_RETRY,
                "organization",
                "The server holds too many requests with no checked key. Send again later.",
            ),
        ),
        other => body_error(other),
    }
}

/// The bytes of an envelope that the handler reads before the key check when the key is only in
/// the DSN of the envelope header. A compressed header can need more bytes than the header limit.
const DSN_PREFIX_BYTES: usize = 2 * http::MAX_ENVELOPE_HEADER_BYTES;

fn too_many(retry_after: u64, scope: &str, detail: &str) -> Response {
    let mut response = error(StatusCode::TOO_MANY_REQUESTS, detail);
    let headers = response.headers_mut();
    headers.insert("retry-after", HeaderValue::from(retry_after));
    if let Ok(value) = HeaderValue::from_str(&format!("{retry_after}::{scope}")) {
        headers.insert("x-sentry-rate-limits", value);
    }
    response
}

/// The 429 of a full spool, or of a project with its full share of the spool. The handlers give
/// it before the body is read, and after the write when the spool became full in between.
fn full_spool(problem: &SpoolError) -> Option<Response> {
    match problem {
        SpoolError::Full => Some(too_many(
            SPOOL_FULL_RETRY,
            "organization",
            "The server has too many events to write. Send again later.",
        )),
        SpoolError::ProjectFull => Some(too_many(
            SPOOL_FULL_RETRY,
            "project",
            "The project has too many events that the server did not write. Send again later.",
        )),
        _ => None,
    }
}

fn decode_error(state: &AppState, problem: &DecodeError) -> Response {
    match problem {
        DecodeError::Busy => rate_limited(
            state,
            too_many(
                BUSY_RETRY,
                "organization",
                "The server decodes too many requests. Send again later.",
            ),
        ),
        DecodeError::Failed => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The server cannot decode the request.",
        ),
    }
}

fn blocked_answer(retry_after: u64) -> Response {
    too_many(
        retry_after,
        "organization",
        "This address sent too many requests with a key that is not valid.",
    )
}

/// A refusal for a request with no valid key.
fn no_valid_key(detail: &str) -> Refusal {
    Refusal::BadKey(error(StatusCode::FORBIDDEN, detail))
}

/// Reads `sentry_key` from a header value such as
/// `Sentry sentry_key=abc, sentry_version=7`.
fn header_key(headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get("x-sentry-auth")
        .or_else(|| {
            headers
                .get("authorization")
                .filter(|v| v.as_bytes().starts_with(b"Sentry "))
        })?
        .to_str()
        .ok()?;
    let value = value.trim();
    let value = value.strip_prefix("Sentry ").unwrap_or(value);
    value.split(',').find_map(|part| {
        let (name, key) = part.trim().split_once('=')?;
        (name.trim() == "sentry_key").then(|| key.trim().to_string())
    })
}

/// The public key and the project id of a DSN:
/// `https://<public_key>@<host>/<project_id>`.
fn dsn_parts(dsn: &str) -> Option<(String, Option<i64>)> {
    let (_, rest) = dsn.split_once("://")?;
    let (user, after) = rest.split_once('@')?;
    let key = user.split(':').next()?.to_string();
    let project = after
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(|id| id.parse().ok());
    (!key.is_empty()).then_some((key, project))
}

/// The key of the query and of the header, before the body. `None` when
/// the request has neither.
fn early_key(query: &HashMap<String, String>, headers: &HeaderMap) -> Result<Option<String>, Refusal> {
    let mut keys: Vec<String> = Vec::new();
    if let Some(key) = query.get("sentry_key").filter(|k| !k.is_empty()) {
        keys.push(key.clone());
    }
    if let Some(key) = header_key(headers) {
        keys.push(key);
    }
    match keys.first() {
        None => Ok(None),
        Some(first) if keys.iter().all(|key| key == first) => Ok(Some(first.clone())),
        Some(_) => Err(no_valid_key("The keys of the request do not match.")),
    }
}

fn no_key() -> Refusal {
    no_valid_key("The request has no key. Send the X-Sentry-Auth header or the sentry_key parameter.")
}

/// The key that the request names, after the match rule.
fn request_key(
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    dsn: Option<&str>,
    project_id: i64,
) -> Result<String, Refusal> {
    let early = early_key(query, headers)?;
    let Some(dsn) = dsn else {
        return early.ok_or_else(no_key);
    };
    let Some((key, dsn_project)) = dsn_parts(dsn) else {
        return Err(no_valid_key("The DSN of the envelope is not valid."));
    };
    if dsn_project.is_some_and(|id| id != project_id) {
        return Err(no_valid_key("The DSN of the envelope names another project."));
    }
    match early {
        Some(early) if early != key => Err(no_valid_key("The keys of the request do not match.")),
        _ => Ok(key),
    }
}

/// The key row after the checks.
struct Accepted {
    key_id: i64,
    key_limit: Option<i64>,
    project_limit: Option<i64>,
}

fn check_key(state: &AppState, public_key: &str, project_id: i64) -> Result<Accepted, Refusal> {
    let snapshot = state.keys().snapshot();
    let key = snapshot
        .keys
        .get(public_key)
        .filter(|key| key.kind == "sentry" && key.project_id == project_id);
    // One text for all these causes. Thus the answer does not tell a
    // caller with no valid key that a key or a project exists.
    let Some(key) = key else {
        return Err(no_valid_key(
            "The key is not valid for this project. The key is unknown, rotated or of another project. Copy the current DSN from the Keys page of the project.",
        ));
    };
    if !key.is_active {
        return Err(no_valid_key("The key is disabled."));
    }
    let project_limit = snapshot.project(project_id).and_then(|p| p.rate_limit_per_minute);
    Ok(Accepted {
        key_id: key.id,
        key_limit: key.rate_limit_per_minute,
        project_limit: state.project_limit(key.rate_limit_per_minute, project_limit),
    })
}

#[derive(Deserialize)]
struct EventProbe {
    #[serde(default)]
    event_id: Option<Value>,
}

/// Checks that the event is a JSON object, and returns its id.
fn event_id(event: &[u8], fallback: Option<&str>) -> Result<String, Response> {
    let probe: EventProbe =
        serde_json::from_slice(event).map_err(|_| error(StatusCode::BAD_REQUEST, "The event is not a JSON object."))?;
    Ok(probe
        .event_id
        .as_ref()
        .and_then(Value::as_str)
        .or(fallback)
        .and_then(normalize::uuid)
        .unwrap_or_else(super::random_event_id))
}

fn project_id(raw: &str) -> Result<i64, Response> {
    raw.parse()
        .map_err(|_| error(StatusCode::NOT_FOUND, "The project id is not a number."))
}

/// The `{project_id}` segment of `/api/{project_id}/envelope/` or `/api/{project_id}/store/`.
fn path_project(path: &str) -> &str {
    path.trim_start_matches('/').split('/').nth(1).unwrap_or_default()
}

/// The query parameters. A repeated name keeps its last value.
fn query_params(uri: &axum::http::Uri) -> HashMap<String, String> {
    form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .into_owned()
        .collect()
}

/// True when the payload of the request is a form field. Then the first
/// line of the body is not the envelope header.
fn is_form(headers: &HeaderMap) -> bool {
    matches!(
        body::media_type(headers).as_str(),
        "application/x-www-form-urlencoded" | "multipart/form-data"
    )
}

/// Finds the key in the DSN of the first line of the envelope. The handler
/// decodes only this line. This is the key step of `envelope()`.
async fn dsn_key(
    state: &AppState,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    raw: &Bytes,
    project_id: i64,
) -> Result<Accepted, Refusal> {
    let (line, decoded) = {
        let headers = headers.clone();
        let raw = raw.clone();
        state
            .decode(move || {
                let mut decoded = 0;
                let line = body::first_line(&headers, &raw, http::MAX_ENVELOPE_HEADER_BYTES, &mut decoded);
                (line, decoded)
            })
            .await
            .map_err(|problem| Refusal::Other(decode_error(state, &problem)))?
    };
    state.metrics().decoded_bytes.add(decoded, &state.now());
    // No key is checked yet, so each refusal counts in the failure limit of the address.
    let line = line.map_err(|problem| Refusal::Unchecked(body_error(&problem)))?;
    let header = match serde_json::from_slice::<Value>(&line) {
        Ok(Value::Object(header)) => header,
        _ if is_form(headers) => return Err(no_key()),
        _ if raw.is_empty() => return Err(Refusal::Unchecked(not_valid(&EnvelopeError::Empty))),
        _ => return Err(Refusal::Unchecked(not_valid(&EnvelopeError::Header))),
    };
    let dsn = header.get("dsn").and_then(Value::as_str);
    request_key(query, headers, dsn, project_id).and_then(|key| check_key(state, &key, project_id))
}

/// The answer for an envelope that does not parse.
fn not_valid(problem: &EnvelopeError) -> Response {
    match problem {
        EnvelopeError::TooManyItems => error(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!("The envelope is not valid: {problem}."),
        ),
        EnvelopeError::NoItems => error(
            StatusCode::BAD_REQUEST,
            &format!("The envelope is not valid: {problem}. To send one event as JSON, use the /store/ endpoint."),
        ),
        other => error(StatusCode::BAD_REQUEST, &format!("The envelope is not valid: {other}.")),
    }
}

/// The envelope after the decode and the parse.
struct Prepared {
    header: Map<String, Value>,
    events: Vec<(String, Bytes)>,
    client_discarded: u64,
    dropped_items: u64,
}

/// Decodes and parses an envelope. It runs on a blocking thread.
fn prepare_envelope(headers: &HeaderMap, raw: Bytes, decoded: &mut u64) -> Result<Prepared, Response> {
    let data = body::decode(headers, raw, http::MAX_ENVELOPE_BYTES, decoded).map_err(|problem| body_error(&problem))?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["envelope", "sentry"]))
        .map_err(|problem| body_error(&problem))?;
    let parsed = envelope::parse(&data).map_err(|problem| not_valid(&problem))?;

    let header_id = parsed.header.get("event_id").and_then(Value::as_str);
    let mut prepared = Prepared {
        header: Map::new(),
        events: Vec::new(),
        client_discarded: 0,
        dropped_items: 0,
    };
    for item in &parsed.items {
        match item.ty() {
            "event" => {
                if item.payload.len() > MAX_EVENT_BYTES {
                    return Err(error(StatusCode::PAYLOAD_TOO_LARGE, "The event is larger than 1 MiB."));
                }
                let id = event_id(item.payload, header_id)?;
                prepared.events.push((id, data.slice_ref(item.payload)));
            }
            "client_report" => {
                prepared.client_discarded = prepared.client_discarded.saturating_add(discarded_events(item.payload));
                prepared.dropped_items += 1;
            }
            _ => prepared.dropped_items += 1,
        }
    }
    prepared.header = parsed.header;
    Ok(prepared)
}

/// `POST /api/{project_id}/envelope/`
pub async fn envelope(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let query = query_params(request.uri());
    let project_id = match project_id(path_project(request.uri().path())) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, mut body) = request.into_parts();
    let limit = http::MAX_ENVELOPE_BYTES;
    let timeout = state.body_timeout();

    // 1. The key of the header or the query, before the body.
    let early = match early_key(&query, &parts.headers) {
        Ok(Some(key)) => match check_key(state, &key, project_id) {
            Ok(accepted) => Some(accepted),
            Err(refusal) => {
                return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
            }
        },
        Ok(None) => {
            body = match blocked_unread(state, &ANSWERS, address, body, limit).await {
                Ok(body) => body,
                Err(response) => return response,
            };
            None
        }
        Err(refusal) => {
            return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
        }
    };

    // 2. With no such key, the key of the DSN in the first line. The handler holds only the first
    //    bytes of the body until the key check passes.
    let (accepted, raw) = match early {
        Some(accepted) => {
            if let Some(answer) = early_limit(state, &accepted, project_id) {
                return full_unread(state, &ANSWERS, body, limit, answer).await;
            }
            if let Err(refusal) = check_encoding(&parts.headers, true) {
                return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
            }
            match body::read(body, limit, timeout).await {
                Ok(raw) => (accepted, raw),
                Err(problem) => return read_error(state, &problem),
            }
        }
        None => {
            if state.spool().is_full()
                && let Some(answer) = full_spool(&SpoolError::Full)
            {
                return full_unread(state, &ANSWERS, body, limit, answer).await;
            }
            if let Err(refusal) = check_encoding(&parts.headers, false) {
                return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
            }
            let prefix =
                match body::read_prefix(body, DSN_PREFIX_BYTES, limit, timeout, state.unverified_budget()).await {
                    Ok(prefix) => prefix,
                    Err(problem) => return unchecked_read_error(state, address, &problem),
                };
            match dsn_key(state, &query, &parts.headers, prefix.head(), project_id).await {
                Ok(accepted) => {
                    if let Some(answer) = early_limit(state, &accepted, project_id) {
                        if prefix.discard(timeout).await > limit {
                            return too_large();
                        }
                        return rate_limited(state, answer);
                    }
                    match prefix.read_rest(limit, timeout).await {
                        Ok(raw) => (accepted, raw),
                        Err(problem) => return read_error(state, &problem),
                    }
                }
                Err(refusal) => {
                    // A body over the limit of the route gets 413, as before the key check.
                    let too_large = prefix.discard(timeout).await > limit;
                    return refused_sized(state, &ANSWERS, address, refusal, too_large);
                }
            }
        }
    };

    // 3. The full decode and the parse.
    let headers = parts.headers.clone();
    let (prepared, decoded) = match state
        .decode(move || {
            let mut decoded = 0;
            let prepared = prepare_envelope(&headers, raw, &mut decoded);
            (prepared, decoded)
        })
        .await
    {
        Ok(result) => result,
        Err(problem) => return decode_error(state, &problem),
    };
    let now = state.now();
    state.metrics().decoded_bytes.add(decoded, &now);
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    // The DSN of the full header must match the key.
    let dsn = prepared.header.get("dsn").and_then(Value::as_str);
    // The key is valid here, so this refusal does not change the failure
    // limit.
    if let Err(refusal) = request_key(&query, &parts.headers, dsn, project_id) {
        return refusal.into_response();
    }

    state.metrics().client_discarded.add(prepared.client_discarded, &now);
    state.metrics().items_dropped.add(prepared.dropped_items, &now);

    let header_id = prepared.header.get("event_id").and_then(Value::as_str);
    if prepared.events.is_empty() {
        state.keys().mark_used(accepted.key_id, now);
        let id = header_id.and_then(normalize::uuid).map(|id| id.replace('-', ""));
        return match id {
            Some(id) => axum::Json(json!({ "id": id })).into_response(),
            None => axum::Json(json!({})).into_response(),
        };
    }

    let first_id = prepared.events[0].0.replace('-', "");
    let source = Source {
        protocol: Protocol::Sentry,
        endpoint: Endpoint::Envelope,
        project_id,
        key_id: accepted.key_id,
    };
    let records = prepared
        .events
        .iter()
        .map(|(id, payload)| Meta::new(&source, id.clone(), &now, client_ip.clone()).record(payload))
        .collect::<serde_json::Result<_>>();
    let records = match records {
        Ok(records) => records,
        Err(problem) => return cannot_store(&problem),
    };
    if let Err(response) = spool(state, &accepted, project_id, records).await {
        return response;
    }
    axum::Json(json!({ "id": first_id })).into_response()
}

/// Decodes one `/store/` event. It runs on a blocking thread.
fn prepare_store(headers: &HeaderMap, raw: Bytes, decoded: &mut u64) -> Result<(String, Bytes), Response> {
    let data =
        body::decode(headers, raw, http::MAX_EVENT_BODY_BYTES, decoded).map_err(|problem| body_error(&problem))?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["sentry", "event"]))
        .map(legacy_body)
        .map_err(|problem| body_error(&problem))?;
    if data.len() > MAX_EVENT_BYTES {
        return Err(error(StatusCode::PAYLOAD_TOO_LARGE, "The event is larger than 1 MiB."));
    }
    let id = event_id(&data, None)?;
    Ok((id, data))
}

/// `POST /api/{project_id}/store/`. The body is one event. A very old
/// client sends the event as base64 of zlib data. The key must be in the
/// header or in the query.
pub async fn store(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let query = query_params(request.uri());
    let project_id = match project_id(path_project(request.uri().path())) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
    let limit = http::MAX_EVENT_BODY_BYTES;

    let accepted = match request_key(&query, &parts.headers, None, project_id)
        .and_then(|key| check_key(state, &key, project_id))
    {
        Ok(accepted) => accepted,
        Err(refusal) => {
            return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
        }
    };
    if let Some(answer) = early_limit(state, &accepted, project_id) {
        return full_unread(state, &ANSWERS, body, limit, answer).await;
    }
    if let Err(refusal) = check_encoding(&parts.headers, true) {
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }
    let raw = match body::read(body, limit, state.body_timeout()).await {
        Ok(raw) => raw,
        Err(problem) => return read_error(state, &problem),
    };
    let headers = parts.headers.clone();
    let (prepared, decoded) = match state
        .decode(move || {
            let mut decoded = 0;
            let prepared = prepare_store(&headers, raw, &mut decoded);
            (prepared, decoded)
        })
        .await
    {
        Ok(result) => result,
        Err(problem) => return decode_error(state, &problem),
    };
    let now = state.now();
    state.metrics().decoded_bytes.add(decoded, &now);
    let (id, data) = match prepared {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };

    let source = Source {
        protocol: Protocol::Sentry,
        endpoint: Endpoint::Store,
        project_id,
        key_id: accepted.key_id,
    };
    let record = match Meta::new(&source, id.clone(), &now, client_ip).record(&data) {
        Ok(record) => record,
        Err(problem) => return cannot_store(&problem),
    };
    if let Err(response) = spool(state, &accepted, project_id, vec![record]).await {
        return response;
    }
    axum::Json(json!({ "id": id.replace('-', "") })).into_response()
}

/// The 429 of a key or a project over its rate limit.
fn over_rate_limit(limited: &Limited) -> Response {
    too_many(
        limited.retry_after,
        limited.scope.sentry_name(),
        "The key or the project is over its rate limit.",
    )
}

/// The 429 before the read of the body: a full spool, a project with its full share of the
/// spool, or a key or a project with no token left in its rate limit. The check of the rate
/// limit takes no token. The handler takes the tokens after the decode, for each event.
fn early_limit(state: &AppState, accepted: &Accepted, project_id: i64) -> Option<Response> {
    if let Some(answer) = state.spool().room(project_id).err().as_ref().and_then(full_spool) {
        return Some(answer);
    }
    state
        .limiter()
        .peek(
            (accepted.key_id, accepted.key_limit),
            (project_id, accepted.project_limit),
            1,
            state.now(),
        )
        .err()
        .map(|limited| over_rate_limit(&limited))
}

/// The 503 answer when the ingest cannot write the records to the spool.
fn cannot_store(problem: &dyn Display) -> Response {
    tracing::error!(error = %problem, "The ingest cannot store the event.");
    let mut response = error(
        StatusCode::SERVICE_UNAVAILABLE,
        "The server cannot store the event now. Send again later.",
    );
    response
        .headers_mut()
        .insert("retry-after", HeaderValue::from(SPOOL_FULL_RETRY));
    response
}

/// Applies the rate limits, writes the records to the spool and counts
/// them.
async fn spool(state: &AppState, accepted: &Accepted, project_id: i64, records: Vec<Vec<u8>>) -> Result<(), Response> {
    let now = state.now();
    let count = u32::try_from(records.len()).unwrap_or(u32::MAX);
    if let Err(limited) = state.limiter().check(
        (accepted.key_id, accepted.key_limit),
        (project_id, accepted.project_limit),
        count,
        now,
    ) {
        return Err(rate_limited(state, over_rate_limit(&limited)));
    }
    match state.spool().append(project_id, records).await {
        Ok(()) => {
            state.metrics().accepted.add(u64::from(count), &now);
            state.keys().mark_used(accepted.key_id, now);
            Ok(())
        }
        Err(problem) => match full_spool(&problem) {
            Some(answer) => Err(rate_limited(state, answer)),
            None => Err(cannot_store(&problem)),
        },
    }
}

/// The sum of `quantity` in the `discarded_events` of a client report. The client gives the
/// numbers, so the sum saturates at `u64::MAX`.
fn discarded_events(payload: &[u8]) -> u64 {
    let Ok(report) = serde_json::from_slice::<Value>(payload) else {
        return 0;
    };
    report
        .get("discarded_events")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("quantity").and_then(Value::as_u64))
                .fold(0, u64::saturating_add)
        })
        .unwrap_or(0)
}

/// An old client sends the event as base64 of zlib data. Any other body
/// stays the same.
fn legacy_body(data: Bytes) -> Bytes {
    let first = data.iter().find(|b| !b.is_ascii_whitespace());
    if first == Some(&b'{') || first.is_none() {
        return data;
    }
    let Ok(compressed) = base64::engine::general_purpose::STANDARD.decode(data.trim_ascii()) else {
        return data;
    };
    let mut json = Vec::new();
    match flate2::read::ZlibDecoder::new(&compressed[..])
        .take(MAX_EVENT_BYTES as u64 + 1)
        .read_to_end(&mut json)
    {
        Ok(_) => Bytes::from(json),
        Err(_) => data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_auth_header_gives_the_key() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-sentry-auth",
            HeaderValue::from_static("Sentry sentry_version=7, sentry_client=sentry.php/4.19.1, sentry_key=abc123"),
        );
        assert_eq!(header_key(&headers).as_deref(), Some("abc123"));
    }

    #[test]
    fn a_dsn_gives_the_key_and_the_project() {
        assert_eq!(
            dsn_parts("http://5f3a@localhost:8080/1"),
            Some(("5f3a".into(), Some(1)))
        );
        assert_eq!(
            dsn_parts("https://key:secret@example.com/path/42/"),
            Some(("key".into(), Some(42)))
        );
        assert_eq!(dsn_parts("not a dsn"), None);
    }

    #[test]
    fn client_reports_count_the_quantity() {
        let report = br#"{"discarded_events":[{"reason":"queue_overflow","category":"error","quantity":3},{"reason":"x","category":"error","quantity":2}]}"#;
        assert_eq!(discarded_events(report), 5);
        assert_eq!(discarded_events(b"nope"), 0);
        let huge = format!(
            r#"{{"discarded_events":[{{"quantity":{max}}},{{"quantity":{max}}}]}}"#,
            max = u64::MAX
        );
        assert_eq!(discarded_events(huge.as_bytes()), u64::MAX);
    }

    #[test]
    fn a_legacy_body_is_decoded() {
        use std::io::Write;
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        zlib.write_all(br#"{"message":"hi"}"#).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(zlib.finish().unwrap());
        assert_eq!(legacy_body(Bytes::from(encoded)), r#"{"message":"hi"}"#);
        assert_eq!(legacy_body(Bytes::from("{}")), "{}");
    }
}
