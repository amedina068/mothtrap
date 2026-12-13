//! The Sentry routes: `POST /api/{project_id}/envelope/` and
//! `POST /api/{project_id}/store/`.
//!
//! The key comes from 3 sources: the `X-Sentry-Auth` header, the
//! `sentry_key` query parameter, and the `dsn` of the envelope header. When
//! two sources are present, they must match. With no source, or with a key
//! that is not active or that belongs to another project, the answer is 403.
//!
//! The order of the checks keeps the cost of a request with no valid key
//! small:
//!
//! 1. The key of the header or the query. When it is not valid, the handler
//!    discards the body with no decode and answers 403.
//! 2. With no such key, the handler decodes only the first line of the
//!    envelope (at most 64 KiB) and reads the key of the DSN.
//! 3. After the key check, the handler decodes and parses the full body on
//!    the blocking threads (`AppState::decode`).

use std::collections::HashMap;
use std::io::Read;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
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

use crate::http::body::{self, BodyError};
use crate::http::ratelimit::Limited;
use crate::pipeline::spool::SpoolError;
use crate::pipeline::worker::{Meta, Source};
use crate::{AppState, DecodeError, client_ip};

/// The seconds that an SDK waits after a 429 for a full spool.
const SPOOL_FULL_RETRY: u64 = 10;
/// The seconds that an SDK waits after a 429 when no decode slot is free.
const BUSY_RETRY: u64 = 1;
/// The failure limiter key for a request with no client address.
pub(crate) const UNKNOWN_ADDRESS: &str = "unknown";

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

fn too_many(retry_after: u64, scope: &str, detail: &str) -> Response {
    let mut response = error(StatusCode::TOO_MANY_REQUESTS, detail);
    let headers = response.headers_mut();
    headers.insert("retry-after", HeaderValue::from(retry_after));
    if let Ok(value) = HeaderValue::from_str(&format!("{retry_after}::{scope}")) {
        headers.insert("x-sentry-rate-limits", value);
    }
    response
}

fn decode_error(state: &AppState, problem: DecodeError) -> Response {
    match problem {
        DecodeError::Busy => {
            state.metrics().rate_limited.add(1, &state.now());
            too_many(
                BUSY_RETRY,
                "organization",
                "The server decodes too many requests. Send again later.",
            )
        }
        DecodeError::Failed => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The server cannot decode the request.",
        ),
    }
}

fn blocked(state: &AppState, retry_after: u64) -> Response {
    state.metrics().rate_limited.add(1, &state.now());
    too_many(
        retry_after,
        "organization",
        "This address sent too many requests with a key that is not valid.",
    )
}

/// Counts a request with no valid key for the client address. Over the
/// limit of the address, the answer is 429 in place of the refusal.
fn refused(state: &AppState, address: &str, refusal: Response) -> Response {
    match state.failures().fail(address, state.now()) {
        Ok(()) => refusal,
        Err(retry_after) => blocked(state, retry_after),
    }
}

/// The early answer before the body is read. The handler discards the body
/// with no decode, so that NGINX does not answer 502. A body over the
/// limit of the route gets 413, as before the key check.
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
fn early_key(
    query: &HashMap<String, String>,
    headers: &HeaderMap,
) -> Result<Option<String>, Response> {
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
        Some(_) => Err(error(
            StatusCode::FORBIDDEN,
            "The keys of the request do not match.",
        )),
    }
}

fn no_key() -> Response {
    error(
        StatusCode::FORBIDDEN,
        "The request has no key. Send the X-Sentry-Auth header or the sentry_key parameter.",
    )
}

/// The key that the request names, after the match rule.
fn request_key(
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    dsn: Option<&str>,
    project_id: i64,
) -> Result<String, Response> {
    let early = early_key(query, headers)?;
    let Some(dsn) = dsn else {
        return early.ok_or_else(no_key);
    };
    let Some((key, dsn_project)) = dsn_parts(dsn) else {
        return Err(error(
            StatusCode::FORBIDDEN,
            "The DSN of the envelope is not valid.",
        ));
    };
    if dsn_project.is_some_and(|id| id != project_id) {
        return Err(error(
            StatusCode::FORBIDDEN,
            "The DSN of the envelope names another project.",
        ));
    }
    match early {
        Some(early) if early != key => Err(error(
            StatusCode::FORBIDDEN,
            "The keys of the request do not match.",
        )),
        _ => Ok(key),
    }
}

/// The key row after the checks.
struct Accepted {
    key_id: i64,
    key_limit: Option<i64>,
    project_limit: Option<i64>,
}

fn check_key(state: &AppState, public_key: &str, project_id: i64) -> Result<Accepted, Response> {
    let snapshot = state.keys().snapshot();
    let key = snapshot
        .keys
        .get(public_key)
        .filter(|key| key.kind == "sentry" && key.project_id == project_id);
    let Some(key) = key else {
        return Err(error(
            StatusCode::FORBIDDEN,
            "The key is not valid for this project.",
        ));
    };
    if !key.is_active {
        return Err(error(StatusCode::FORBIDDEN, "The key is disabled."));
    }
    let project_limit = snapshot
        .project(project_id)
        .and_then(|p| p.rate_limit_per_minute);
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
    let probe: EventProbe = serde_json::from_slice(event)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "The event is not a JSON object."))?;
    Ok(probe
        .event_id
        .as_ref()
        .and_then(Value::as_str)
        .or(fallback)
        .and_then(normalize::uuid)
        .unwrap_or_else(normalize::random_uuid))
}

fn project_id(raw: &str) -> Result<i64, Response> {
    raw.parse()
        .map_err(|_| error(StatusCode::NOT_FOUND, "The project id is not a number."))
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
/// decodes only this line.
async fn dsn_key(
    state: &AppState,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    raw: &Bytes,
    project_id: i64,
) -> Result<Accepted, (Response, bool)> {
    let (line, decoded) = {
        let headers = headers.clone();
        let raw = raw.clone();
        state
            .decode(move || {
                let mut decoded = 0;
                let line = body::first_line(
                    &headers,
                    &raw,
                    http::MAX_ENVELOPE_HEADER_BYTES,
                    &mut decoded,
                );
                (line, decoded)
            })
            .await
            .map_err(|problem| (decode_error(state, problem), false))?
    };
    state.metrics().decoded_bytes.add(decoded, &state.now());
    let line = line.map_err(|problem| (body_error(&problem), false))?;
    let header = match serde_json::from_slice::<Value>(&line) {
        Ok(Value::Object(header)) => header,
        _ if is_form(headers) => return Err((no_key(), true)),
        _ => {
            return Err((
                error(
                    StatusCode::BAD_REQUEST,
                    &format!("The envelope is not valid: {}.", EnvelopeError::Header),
                ),
                false,
            ));
        }
    };
    let dsn = header.get("dsn").and_then(Value::as_str);
    request_key(query, headers, dsn, project_id)
        .and_then(|key| check_key(state, &key, project_id))
        .map_err(|refusal| (refusal, true))
}

/// The envelope after the decode and the parse.
struct Prepared {
    header: Map<String, Value>,
    events: Vec<(String, Bytes)>,
    client_discarded: u64,
    dropped_items: u64,
}

/// Decodes and parses an envelope. It runs on a blocking thread.
fn prepare_envelope(
    headers: &HeaderMap,
    raw: Bytes,
    decoded: &mut u64,
) -> Result<Prepared, Response> {
    let data = body::decode(headers, raw, http::MAX_ENVELOPE_BYTES, decoded)
        .map_err(|problem| body_error(&problem))?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["envelope", "sentry"]))
        .map_err(|problem| body_error(&problem))?;
    let parsed = envelope::parse(&data).map_err(|problem| match problem {
        EnvelopeError::TooManyItems => error(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!("The envelope is not valid: {problem}."),
        ),
        other => error(
            StatusCode::BAD_REQUEST,
            &format!("The envelope is not valid: {other}."),
        ),
    })?;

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
                    return Err(error(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "The event is larger than 1 MiB.",
                    ));
                }
                let id = event_id(item.payload, header_id)?;
                prepared.events.push((id, data.slice_ref(item.payload)));
            }
            "client_report" => {
                prepared.client_discarded += discarded_events(item.payload);
                prepared.dropped_items += 1;
            }
            _ => prepared.dropped_items += 1,
        }
    }
    prepared.header = parsed.header;
    Ok(prepared)
}

/// `POST /api/{project_id}/envelope/`
pub async fn envelope(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let project_id = match project_id(&project) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let client_ip = client_ip(&request);
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
    let limit = http::MAX_ENVELOPE_BYTES;

    // 1. The key of the header or the query, before the body.
    let early = match early_key(&query, &parts.headers) {
        Ok(Some(key)) => match check_key(&state, &key, project_id) {
            Ok(accepted) => Some(accepted),
            Err(refusal) => return refuse_unread(&state, address, body, limit, refusal).await,
        },
        Ok(None) => {
            if let Some(retry_after) = state.failures().blocked(address, state.now()) {
                if body::drain(body).await > limit {
                    return too_large();
                }
                return blocked(&state, retry_after);
            }
            None
        }
        Err(refusal) => return refuse_unread(&state, address, body, limit, refusal).await,
    };
    let raw = match body::read(body, limit).await {
        Ok(raw) => raw,
        Err(e) => return body_error(&e),
    };

    // 2. With no such key, the key of the DSN in the first line.
    let accepted = match early {
        Some(accepted) => accepted,
        None => match dsn_key(&state, &query, &parts.headers, &raw, project_id).await {
            Ok(accepted) => accepted,
            Err((refusal, true)) => return refused(&state, address, refusal),
            Err((response, false)) => return response,
        },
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
        Err(problem) => return decode_error(&state, problem),
    };
    let now = state.now();
    state.metrics().decoded_bytes.add(decoded, &now);
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    // The DSN of the full header must match the key.
    let dsn = prepared.header.get("dsn").and_then(Value::as_str);
    if let Err(refusal) = request_key(&query, &parts.headers, dsn, project_id) {
        return refusal;
    }

    state
        .metrics()
        .client_discarded
        .add(prepared.client_discarded, &now);
    state
        .metrics()
        .items_dropped
        .add(prepared.dropped_items, &now);

    let header_id = prepared.header.get("event_id").and_then(Value::as_str);
    if prepared.events.is_empty() {
        state.keys().mark_used(accepted.key_id, now);
        let id = header_id
            .and_then(normalize::uuid)
            .map(|id| id.replace('-', ""));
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
        .map(|(id, payload)| {
            Meta::new(&source, id.clone(), &now, client_ip.clone()).record(payload)
        })
        .collect();
    if let Err(response) = spool(&state, &accepted, project_id, records).await {
        return response;
    }
    axum::Json(json!({ "id": first_id })).into_response()
}

/// Decodes one `/store/` event. It runs on a blocking thread.
fn prepare_store(
    headers: &HeaderMap,
    raw: Bytes,
    decoded: &mut u64,
) -> Result<(String, Bytes), Response> {
    let data = body::decode(headers, raw, http::MAX_EVENT_BODY_BYTES, decoded)
        .map_err(|problem| body_error(&problem))?;
    let data = tokio::runtime::Handle::current()
        .block_on(body::payload(headers, data, &["sentry", "event"]))
        .map(legacy_body)
        .map_err(|problem| body_error(&problem))?;
    if data.len() > MAX_EVENT_BYTES {
        return Err(error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "The event is larger than 1 MiB.",
        ));
    }
    let id = event_id(&data, None)?;
    Ok((id, data))
}

/// `POST /api/{project_id}/store/`. The body is one event. A very old
/// client sends the event as base64 of zlib data. The key must be in the
/// header or in the query.
pub async fn store(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let project_id = match project_id(&project) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let client_ip = client_ip(&request);
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
    let limit = http::MAX_EVENT_BODY_BYTES;

    let accepted = match request_key(&query, &parts.headers, None, project_id)
        .and_then(|key| check_key(&state, &key, project_id))
    {
        Ok(accepted) => accepted,
        Err(refusal) => return refuse_unread(&state, address, body, limit, refusal).await,
    };
    let raw = match body::read(body, limit).await {
        Ok(raw) => raw,
        Err(e) => return body_error(&e),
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
        Err(problem) => return decode_error(&state, problem),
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
    let record = Meta::new(&source, id.clone(), &now, client_ip).record(&data);
    if let Err(response) = spool(&state, &accepted, project_id, vec![record]).await {
        return response;
    }
    axum::Json(json!({ "id": id.replace('-', "") })).into_response()
}

/// Applies the rate limits, writes the records to the spool and counts
/// them.
async fn spool(
    state: &AppState,
    accepted: &Accepted,
    project_id: i64,
    records: Vec<Vec<u8>>,
) -> Result<(), Response> {
    let now = state.now();
    let count = records.len() as u32;
    if let Err(Limited {
        scope, retry_after, ..
    }) = state.limiter().check(
        (accepted.key_id, accepted.key_limit),
        (project_id, accepted.project_limit),
        count,
        now,
    ) {
        state.metrics().rate_limited.add(1, &now);
        return Err(too_many(
            retry_after,
            scope.sentry_name(),
            "The key or the project is over its rate limit.",
        ));
    }
    match state.spool().append(project_id, records).await {
        Ok(()) => {
            state.metrics().accepted.add(u64::from(count), &now);
            state.keys().mark_used(accepted.key_id, now);
            Ok(())
        }
        Err(SpoolError::Full) => {
            state.metrics().rate_limited.add(1, &now);
            Err(too_many(
                SPOOL_FULL_RETRY,
                "organization",
                "The server has too many events to write. Send again later.",
            ))
        }
        Err(SpoolError::ProjectFull) => {
            state.metrics().rate_limited.add(1, &now);
            Err(too_many(
                SPOOL_FULL_RETRY,
                "project",
                "The project has too many events that the server did not write. Send again later.",
            ))
        }
        Err(other) => {
            tracing::error!(error = %other, "The ingest cannot write to the spool.");
            let mut response = error(
                StatusCode::SERVICE_UNAVAILABLE,
                "The server cannot store the event now. Send again later.",
            );
            response
                .headers_mut()
                .insert("retry-after", HeaderValue::from(SPOOL_FULL_RETRY));
            Err(response)
        }
    }
}

/// The sum of `quantity` in the `discarded_events` of a client report.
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
                .sum()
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
            HeaderValue::from_static(
                "Sentry sentry_version=7, sentry_client=sentry.php/4.19.1, sentry_key=abc123",
            ),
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
