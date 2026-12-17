//! The route of the ingest protocol v1: `POST /api/ingest/v1/batch`. `docs/ingest-v1.md` is the
//! protocol.
//!
//! The handler runs the key checks of section 3 before it reads the body:
//!
//! 1. The router gives `404 unknown_version` to a path with another version (`unknown_version`).
//! 2. A client address over its failure limit gets `429 too_many_failures`.
//! 3. The key must be present (`401 missing_key`) and have the key form (`401 malformed_key`).
//! 4. The key must exist, have `kind = rustybar` and be active (`403 invalid_key` or
//!    `403 key_disabled`). A server key is found by its digest (`project_keys::digest`), a browser
//!    key by its value.
//! 5. The scope must fit the request: a server key in the query gets `403 key_in_query`, and a
//!    server key with an `Origin` header gets `403 server_key_in_browser`.
//! 6. The spool must have room for the project (`429 spool_full`), and the key and the project
//!    must have a token in their rate limits (`429 rate_limited`).
//!
//! A refusal at step 3 or 4 counts in the failure limit of the client address. Each early answer
//! reads and discards the body first, so that NGINX does not answer 502.
//!
//! Then the handler checks the `Content-Type` (`415 unsupported_media_type`) and the
//! `Content-Encoding` (`415 unsupported_encoding`), reads the body, decodes it on the blocking
//! threads and checks the shape of the batch. It writes one spool record for each accepted event
//! item. The worker normalizes the events later.
//!
//! The rate limit takes one token for each accepted event, or none (a plain take). Slice S5 adds
//! the partial take, the `RateLimit-*` headers and `Rustybar-Rate-Limits`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::Arc;

use axum::extract::Request;
use axum::http::header::{AUTHORIZATION, ORIGIN};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use ingest_core::limits::{MAX_EVENT_BYTES, http};
use ingest_core::model::{Endpoint, Protocol};
use ingest_core::normalize;
use ingest_core::normalize::rustybar::Batch;
use serde_json::value::RawValue;
use serde_json::{Value, json};

use crate::actions::project_keys::{BROWSER_KEY_PREFIX, SERVER_KEY_PREFIX, digest};
use crate::ingest::http::body::{self, BodyError};
use crate::ingest::http::ratelimit::Limited;
use crate::ingest::http::refusal::{
    Answers, BUSY_RETRY, Refusal, SPOOL_FULL_RETRY, UNKNOWN_ADDRESS, blocked_unread, full_unread, rate_limited,
    refuse_unread,
};
use crate::ingest::keys::Snapshot;
use crate::ingest::pipeline::spool::SpoolError;
use crate::ingest::pipeline::worker::{Meta, Source};
use crate::ingest::store::KeyRow;
use crate::ingest::{AppState, DecodeError};
use crate::support::crypto::constant_time_eq;

/// The highest protocol version of this server. Each answer of the v1 routes has it in the
/// `Rustybar-Protocol` header.
pub const PROTOCOL_VERSION: &str = "1.0";

/// The page of the protocol. The `docs` URL of an error answer is this page with the anchor of
/// the error code, for example `#invalid_key`. The page is in the repo, so the URL does not
/// depend on `APP_URL`.
pub const DOCS_URL: &str = "https://github.com/amedina068/rustybar/blob/main/docs/ingest-v1.md";

/// The item type of an event. Protocol 1.0 accepts no other type.
const EVENT_TYPE: &str = "event";

/// The v1 answers of the shared refusals.
const ANSWERS: Answers = Answers {
    too_large: || error(Code::BodyTooLarge),
    blocked: blocked_answer,
};

/// The error codes of the protocol, section 6, that this server sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    InvalidJson,
    InvalidBatch,
    TooManyItems,
    MissingKey,
    MalformedKey,
    InvalidKey,
    KeyDisabled,
    KeyInQuery,
    ServerKeyInBrowser,
    UnknownVersion,
    MethodNotAllowed,
    BodyTimeout,
    BodyTooLarge,
    UnsupportedMediaType,
    UnsupportedEncoding,
    NoItemAccepted,
    RateLimited,
    SpoolFull,
    TooManyFailures,
    Busy,
    InternalError,
    CannotStore,
    InvalidItem,
    UnsupportedItemType,
    ItemTooLarge,
}

impl Code {
    /// The `code` text of the answer.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::InvalidJson => "invalid_json",
            Code::InvalidBatch => "invalid_batch",
            Code::TooManyItems => "too_many_items",
            Code::MissingKey => "missing_key",
            Code::MalformedKey => "malformed_key",
            Code::InvalidKey => "invalid_key",
            Code::KeyDisabled => "key_disabled",
            Code::KeyInQuery => "key_in_query",
            Code::ServerKeyInBrowser => "server_key_in_browser",
            Code::UnknownVersion => "unknown_version",
            Code::MethodNotAllowed => "method_not_allowed",
            Code::BodyTimeout => "body_timeout",
            Code::BodyTooLarge => "body_too_large",
            Code::UnsupportedMediaType => "unsupported_media_type",
            Code::UnsupportedEncoding => "unsupported_encoding",
            Code::NoItemAccepted => "no_item_accepted",
            Code::RateLimited => "rate_limited",
            Code::SpoolFull => "spool_full",
            Code::TooManyFailures => "too_many_failures",
            Code::Busy => "busy",
            Code::InternalError => "internal_error",
            Code::CannotStore => "cannot_store",
            Code::InvalidItem => "invalid_item",
            Code::UnsupportedItemType => "unsupported_item_type",
            Code::ItemTooLarge => "item_too_large",
        }
    }

    /// The HTTP status of a batch error. An item error has the status of the batch answer.
    pub fn status(self) -> StatusCode {
        match self {
            Code::InvalidJson | Code::InvalidBatch | Code::TooManyItems => StatusCode::BAD_REQUEST,
            Code::MissingKey | Code::MalformedKey => StatusCode::UNAUTHORIZED,
            Code::InvalidKey | Code::KeyDisabled | Code::KeyInQuery | Code::ServerKeyInBrowser => StatusCode::FORBIDDEN,
            Code::UnknownVersion => StatusCode::NOT_FOUND,
            Code::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Code::BodyTimeout => StatusCode::REQUEST_TIMEOUT,
            Code::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Code::UnsupportedMediaType | Code::UnsupportedEncoding => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Code::NoItemAccepted | Code::InvalidItem | Code::UnsupportedItemType | Code::ItemTooLarge => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Code::RateLimited | Code::SpoolFull | Code::TooManyFailures | Code::Busy => StatusCode::TOO_MANY_REQUESTS,
            Code::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
            Code::CannotStore => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    /// The text for people. It can change. `code` is the stable value.
    pub fn message(self) -> &'static str {
        match self {
            Code::InvalidJson => "The request body is not JSON.",
            Code::InvalidBatch => {
                "The JSON is not a batch. A batch is an object with a list of 1 to 100 items, and each item has a type and data."
            }
            Code::TooManyItems => "The batch has more than 100 items. Split the batch.",
            Code::MissingKey => {
                "The request has no key. Send the key in the Authorization header: Bearer <key>. A browser key can also go in the key query parameter."
            }
            Code::MalformedKey => {
                "The key does not have the form of a rustybar key: rbs_ or rbp_ and 32 lowercase hex characters."
            }
            Code::InvalidKey => {
                "The key is not valid for this endpoint. Copy the current key from the Keys page of the project."
            }
            Code::KeyDisabled => "The key is disabled. Turn the key on, or use another key of the project.",
            Code::KeyInQuery => {
                "A server key must not go in the query string. Send it in the Authorization header, and rotate the key."
            }
            Code::ServerKeyInBrowser => {
                "A server key must not go into a browser page. Use the browser key of the project, and rotate the server key."
            }
            Code::UnknownVersion => "This server does not know this version of the ingest protocol.",
            Code::MethodNotAllowed => "Send the batch with POST.",
            Code::BodyTimeout => "The request body did not arrive in time.",
            Code::BodyTooLarge => "The request body is larger than 20 MiB, before or after decompression.",
            Code::UnsupportedMediaType => "Send the batch with Content-Type: application/json or text/plain.",
            Code::UnsupportedEncoding => {
                "The Content-Encoding is not supported, or the body does not decode. Send gzip, zstd or no encoding."
            }
            Code::NoItemAccepted => "The server accepted no item of the batch. Each item has a rejection.",
            Code::RateLimited => "The key or the project is over its rate limit. Send again after Retry-After.",
            Code::SpoolFull => "The server has too many events to write. Send again after Retry-After.",
            Code::TooManyFailures => {
                "This address sent too many requests with a key that is not valid. Send again after Retry-After."
            }
            Code::Busy => "The server is busy. Send again after Retry-After.",
            Code::InternalError => "The server cannot read the batch because of a fault.",
            Code::CannotStore => "The server cannot store the batch now. Send again later.",
            Code::InvalidItem => {
                "The item is not valid: the type is not a string, the id is not a UUID, or the data is not an object."
            }
            Code::UnsupportedItemType => "This server accepts only the item type event.",
            Code::ItemTooLarge => "The JSON of the item data is larger than 1 MiB.",
        }
    }

    /// The `docs` URL: the anchor of the code in `docs/ingest-v1.md`.
    pub fn docs(self) -> String {
        format!("{DOCS_URL}#{}", self.as_str())
    }

    /// The `error` object of an answer.
    fn body(self) -> Value {
        json!({ "code": self.as_str(), "message": self.message(), "docs": self.docs() })
    }
}

/// Adds `Rustybar-Protocol` to an answer.
fn with_protocol(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert("rustybar-protocol", HeaderValue::from_static(PROTOCOL_VERSION));
    response
}

/// An error answer: the status of the code and `{"error": {"code", "message", "docs"}}`.
pub fn error(code: Code) -> Response {
    with_protocol((code.status(), axum::Json(json!({ "error": code.body() }))).into_response())
}

/// An error answer with `Retry-After` in whole seconds.
fn retry_later(code: Code, retry_after: u64) -> Response {
    let mut response = error(code);
    response
        .headers_mut()
        .insert("retry-after", HeaderValue::from(retry_after));
    response
}

fn blocked_answer(retry_after: u64) -> Response {
    retry_later(Code::TooManyFailures, retry_after)
}

/// A refusal of a key that is not valid. It counts in the failure limit of the address.
fn bad_key(code: Code) -> Refusal {
    Refusal::BadKey(error(code))
}

/// The answer for a path with a protocol version that this server does not know.
pub async fn unknown_version(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let refusal = Refusal::Other(error(Code::UnknownVersion));
    refuse_unread(
        state,
        &ANSWERS,
        address,
        request.into_body(),
        http::MAX_ENVELOPE_BYTES,
        refusal,
    )
    .await
}

/// True when the text has the form of a rustybar key: `^rb[sp]_[0-9a-f]{32}$`.
fn key_form(key: &str) -> bool {
    let Some(hex) = key
        .strip_prefix(SERVER_KEY_PREFIX)
        .or_else(|| key.strip_prefix(BROWSER_KEY_PREFIX))
    else {
        return false;
    };
    hex.len() == 32 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The key of the `Authorization` header. `Err` when the header is not `Bearer <key>`.
fn header_key(headers: &HeaderMap) -> Result<Option<String>, Refusal> {
    let Some(value) = headers.get(AUTHORIZATION) else {
        return Ok(None);
    };
    let value = value.to_str().map_err(|_| bad_key(Code::MalformedKey))?.trim();
    match value.split_once(' ') {
        Some((scheme, key)) if scheme.eq_ignore_ascii_case("bearer") => Ok(Some(key.trim().to_owned())),
        _ => Err(bad_key(Code::MalformedKey)),
    }
}

/// The key of the `key` query parameter. A repeated name keeps its last value.
fn query_key(uri: &axum::http::Uri) -> Option<String> {
    form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .filter(|(name, _)| name == "key")
        .map(|(_, value)| value.into_owned())
        .last()
        .filter(|key| !key.is_empty())
}

/// The key checks of section 3, steps 3 to 5. A key that is not valid is a `BadKey` refusal. A
/// valid key with the wrong scope is not, because the key itself is correct.
fn check_key(snapshot: &Snapshot, headers: &HeaderMap, uri: &axum::http::Uri) -> Result<KeyRow, Refusal> {
    let header = header_key(headers)?;
    let query = query_key(uri);
    let presented = match (&header, &query) {
        (None, None) => return Err(bad_key(Code::MissingKey)),
        (Some(header), Some(query)) if !constant_time_eq(header.as_bytes(), query.as_bytes()) => {
            return Err(bad_key(Code::InvalidKey));
        }
        (Some(key), _) | (None, Some(key)) => key,
    };
    if !key_form(presented) {
        return Err(bad_key(Code::MalformedKey));
    }
    let server = presented.starts_with(SERVER_KEY_PREFIX);
    // The database keeps only the digest of a server key. A browser key is public and stays in
    // clear text.
    let stored = if server {
        digest(presented).map(|value| value.as_str().to_owned())
    } else {
        Some(presented.clone())
    };
    let scope = if server { "server" } else { "browser" };
    // One answer for an unknown key, a rotated key and a key of another kind or scope, as the
    // Sentry route does. Thus the answer does not tell which keys exist.
    let key = stored
        .as_deref()
        .and_then(|stored| {
            snapshot
                .keys
                .get(stored)
                .filter(|key| constant_time_eq(key.public_key.as_bytes(), stored.as_bytes()))
        })
        .filter(|key| key.kind == "rustybar" && key.scope.as_deref() == Some(scope))
        .ok_or_else(|| bad_key(Code::InvalidKey))?;
    if !key.is_active {
        return Err(bad_key(Code::KeyDisabled));
    }
    if server && query.is_some() {
        return Err(Refusal::Other(error(Code::KeyInQuery)));
    }
    if server && headers.contains_key(ORIGIN) {
        return Err(Refusal::Other(error(Code::ServerKeyInBrowser)));
    }
    Ok(key.clone())
}

/// The rate limits of a key: the limit of the key, and the limit of its project.
fn limits(state: &AppState, snapshot: &Snapshot, key: &KeyRow) -> [(i64, Option<i64>); 2] {
    let project_limit = state.project_limit(
        key.rate_limit_per_minute,
        snapshot.project(key.project_id).and_then(|p| p.rate_limit_per_minute),
    );
    [(key.id, key.rate_limit_per_minute), (key.project_id, project_limit)]
}

/// The 429 of a full spool, or of a project with its full share of the spool.
fn full_spool(problem: &SpoolError) -> Option<Response> {
    matches!(problem, SpoolError::Full | SpoolError::ProjectFull)
        .then(|| retry_later(Code::SpoolFull, SPOOL_FULL_RETRY))
}

fn over_rate_limit(limited: &Limited) -> Response {
    retry_later(Code::RateLimited, limited.retry_after)
}

/// The 503 answer when the ingest cannot write the records to the spool.
fn cannot_store(problem: &dyn Display) -> Response {
    tracing::error!(error = %problem, "The ingest cannot store the batch.");
    retry_later(Code::CannotStore, SPOOL_FULL_RETRY)
}

/// `Content-Type` must be JSON or text. A browser sends `text/plain` to skip the preflight. A
/// request with no `Content-Type` is read as JSON.
fn media_type_ok(headers: &HeaderMap) -> bool {
    matches!(
        body::media_type(headers).as_str(),
        "" | "application/json" | "text/plain"
    )
}

/// The answer of a body that the handler cannot read or decode.
fn read_error(problem: &BodyError) -> Response {
    match problem {
        BodyError::TooLarge => error(Code::BodyTooLarge),
        BodyError::Timeout => error(Code::BodyTimeout),
        BodyError::UnsupportedEncoding(_) | BodyError::TooManyCodings | BodyError::Decode(_) => {
            error(Code::UnsupportedEncoding)
        }
        BodyError::Read | BodyError::LongHeader(_) => error(Code::InvalidJson),
        BodyError::Busy => retry_later(Code::Busy, BUSY_RETRY),
    }
}

/// The result of one item.
enum ItemResult {
    /// An event item: its id and the bytes of `data`.
    Accepted { id: String, data: Bytes },
    /// A rejected item: the id that the SDK sent, the code and the JSON pointer of the problem.
    Rejected {
        id: Option<String>,
        code: Code,
        path: String,
    },
}

/// The batch after the decode and the shape check.
struct Prepared {
    batch: Batch,
    items: Vec<ItemResult>,
}

/// The fields of a batch. The handler drops each other field.
#[derive(serde::Deserialize)]
struct WireBatch<'a> {
    #[serde(default, borrow)]
    sent_at: Option<&'a RawValue>,
    #[serde(default, borrow)]
    sdk: Option<&'a RawValue>,
    #[serde(default, borrow)]
    items: Option<&'a RawValue>,
}

/// True when the JSON text is `null`.
fn is_null(raw: &RawValue) -> bool {
    raw.get() == "null"
}

/// True when the JSON text is an object.
fn is_object(raw: &RawValue) -> bool {
    raw.get().starts_with('{')
}

/// The `sent_at` and `sdk` of the batch. The handler keeps a value only when it has the correct
/// type and fits its limit. The worker applies the field limits of the model.
fn batch_fields(wire: &WireBatch<'_>) -> Batch {
    let sent_at = wire
        .sent_at
        .and_then(|raw| serde_json::from_str::<String>(raw.get()).ok())
        .filter(|text| text.chars().count() <= http::MAX_SENT_AT_CHARS);
    let sdk = wire
        .sdk
        .filter(|raw| is_object(raw) && raw.get().len() <= http::MAX_BATCH_SDK_BYTES)
        .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok());
    Batch { sdk, sent_at }
}

/// Decodes the body and checks the shape of the batch. It runs on a blocking thread.
fn prepare(headers: &HeaderMap, raw: Bytes, decoded: &mut u64) -> Result<Prepared, Response> {
    let data = body::decode(headers, raw, http::MAX_ENVELOPE_BYTES, decoded).map_err(|problem| read_error(&problem))?;
    // The first parse checks only the JSON syntax. Thus a body that is JSON but not a batch gets
    // `invalid_batch`, not `invalid_json`.
    let whole: &RawValue = serde_json::from_slice(&data).map_err(|_| error(Code::InvalidJson))?;
    if !is_object(whole) {
        return Err(error(Code::InvalidBatch));
    }
    let wire: WireBatch<'_> = serde_json::from_str(whole.get()).map_err(|_| error(Code::InvalidBatch))?;
    let items: Vec<&RawValue> = wire
        .items
        .and_then(|raw| serde_json::from_str(raw.get()).ok())
        .ok_or_else(|| error(Code::InvalidBatch))?;
    if items.is_empty() {
        return Err(error(Code::InvalidBatch));
    }
    if items.len() > http::MAX_ENVELOPE_ITEMS {
        return Err(error(Code::TooManyItems));
    }
    let items = items
        .iter()
        .enumerate()
        .map(|(index, item)| check_item(index, item, &data))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Prepared {
        batch: batch_fields(&wire),
        items,
    })
}

/// Checks the shape of one item. An item that is not an object, or that has no `type` or no
/// `data`, makes the whole batch `invalid_batch`. Each other problem rejects only the item.
fn check_item(index: usize, item: &RawValue, body: &Bytes) -> Result<ItemResult, Response> {
    if !is_object(item) {
        return Err(error(Code::InvalidBatch));
    }
    let fields: HashMap<String, &RawValue> = serde_json::from_str(item.get()).map_err(|_| error(Code::InvalidBatch))?;
    let present = |name: &str| fields.get(name).copied().filter(|raw| !is_null(raw));
    let (Some(ty), Some(data)) = (present("type"), present("data")) else {
        return Err(error(Code::InvalidBatch));
    };
    let given_id = present("id").map(|raw| serde_json::from_str::<String>(raw.get()));
    let shown_id = given_id.as_ref().and_then(|id| id.as_ref().ok()).cloned();
    let reject = |code: Code, field: &str| ItemResult::Rejected {
        id: shown_id.clone(),
        code,
        path: format!("/items/{index}/{field}"),
    };

    match serde_json::from_str::<String>(ty.get()) {
        Ok(ty) if ty == EVENT_TYPE => {}
        Ok(_) => return Ok(reject(Code::UnsupportedItemType, "type")),
        Err(_) => return Ok(reject(Code::InvalidItem, "type")),
    }
    let id = match given_id {
        None => super::random_event_id(),
        Some(Ok(id)) => match normalize::uuid(&id) {
            Some(id) => id,
            None => return Ok(reject(Code::InvalidItem, "id")),
        },
        Some(Err(_)) => return Ok(reject(Code::InvalidItem, "id")),
    };
    if !is_object(data) {
        return Ok(reject(Code::InvalidItem, "data"));
    }
    if data.get().len() > MAX_EVENT_BYTES {
        return Ok(reject(Code::ItemTooLarge, "data"));
    }
    Ok(ItemResult::Accepted {
        id,
        data: body.slice_ref(data.get().as_bytes()),
    })
}

/// The body of a `202` or `422` answer: one entry for each item, in the order of the request.
fn summary(project_id: i64, items: &[ItemResult]) -> (usize, Value) {
    let accepted = items
        .iter()
        .filter(|item| matches!(item, ItemResult::Accepted { .. }))
        .count();
    let entries: Vec<Value> = items
        .iter()
        .map(|item| match item {
            ItemResult::Accepted { id, .. } => json!({ "id": id, "status": "accepted" }),
            ItemResult::Rejected { id, code, path } => json!({
                "id": id,
                "status": "rejected",
                "error": { "code": code.as_str(), "message": code.message(), "path": path },
            }),
        })
        .collect();
    let body = json!({
        "protocol": PROTOCOL_VERSION,
        "project_id": project_id,
        "accepted": accepted,
        "rejected": items.len() - accepted,
        "items": entries,
    });
    (accepted, body)
}

/// `POST /api/ingest/v1/batch`
pub async fn batch(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
    let limit = http::MAX_ENVELOPE_BYTES;

    if parts.method != Method::POST {
        let refusal = Refusal::Other(error(Code::MethodNotAllowed));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }
    // Step 2: the failure limit of the address, before each other check.
    let body = match blocked_unread(state, &ANSWERS, address, body, limit).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    // Steps 3 to 5: the key.
    let snapshot: Arc<Snapshot> = state.keys().snapshot();
    let key = match check_key(&snapshot, &parts.headers, &parts.uri) {
        Ok(key) => key,
        Err(refusal) => return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await,
    };
    // Step 6: the spool and the rate limits, before the read. The peek takes no token.
    if let Some(answer) = state.spool().room(key.project_id).err().as_ref().and_then(full_spool) {
        return full_unread(state, &ANSWERS, body, limit, answer).await;
    }
    let [key_limit, project_limit] = limits(state, &snapshot, &key);
    if let Err(limited) = state.limiter().peek(key_limit, project_limit, 1, state.now()) {
        return full_unread(state, &ANSWERS, body, limit, over_rate_limit(&limited)).await;
    }
    // The headers of the body, before the read.
    if !media_type_ok(&parts.headers) {
        let refusal = Refusal::Other(error(Code::UnsupportedMediaType));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }
    if let Err(problem) = body::check_encoding(&parts.headers) {
        let refusal = Refusal::Other(read_error(&problem));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }

    let raw = match body::read(body, limit, state.body_timeout()).await {
        Ok(raw) => raw,
        Err(problem) => return read_error(&problem),
    };
    let headers = parts.headers.clone();
    let (prepared, decoded) = match state
        .decode(move || {
            let mut decoded = 0;
            let prepared = prepare(&headers, raw, &mut decoded);
            (prepared, decoded)
        })
        .await
    {
        Ok(result) => result,
        Err(DecodeError::Busy) => return rate_limited(state, retry_later(Code::Busy, BUSY_RETRY)),
        Err(DecodeError::Failed) => return error(Code::InternalError),
    };
    let now = state.now();
    state.metrics().decoded_bytes.add(decoded, &now);
    let Prepared { batch, items } = match prepared {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };

    let (accepted, mut answer) = summary(key.project_id, &items);
    state.metrics().items_dropped.add((items.len() - accepted) as u64, &now);
    if accepted == 0 {
        state.keys().mark_used(key.id, now);
        answer["error"] = Code::NoItemAccepted.body();
        return with_protocol((StatusCode::UNPROCESSABLE_ENTITY, axum::Json(answer)).into_response());
    }

    let count = u32::try_from(accepted).unwrap_or(u32::MAX);
    if let Err(limited) = state.limiter().check(key_limit, project_limit, count, now) {
        return rate_limited(state, over_rate_limit(&limited));
    }
    let source = Source {
        protocol: Protocol::Rustybar,
        endpoint: Endpoint::Batch,
        project_id: key.project_id,
        key_id: key.id,
    };
    let records = items
        .into_iter()
        .filter_map(|item| match item {
            ItemResult::Accepted { id, data } => Some(
                Meta::new(&source, id, &now, client_ip.clone())
                    .with_batch(batch.clone())
                    .record(&data),
            ),
            ItemResult::Rejected { .. } => None,
        })
        .collect::<serde_json::Result<Vec<_>>>();
    let records = match records {
        Ok(records) => records,
        Err(problem) => return cannot_store(&problem),
    };
    match state.spool().append(key.project_id, records).await {
        Ok(()) => {
            state.metrics().accepted.add(u64::from(count), &now);
            state.keys().mark_used(key.id, now);
            with_protocol((StatusCode::ACCEPTED, axum::Json(answer)).into_response())
        }
        Err(problem) => match full_spool(&problem) {
            Some(answer) => rate_limited(state, answer),
            None => cannot_store(&problem),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_form() {
        assert!(key_form("rbs_0123456789abcdef0123456789abcdef"));
        assert!(key_form("rbp_0123456789abcdef0123456789abcdef"));
        assert!(!key_form("rbs_0123456789ABCDEF0123456789abcdef"));
        assert!(!key_form("rbx_0123456789abcdef0123456789abcdef"));
        assert!(!key_form("rbs_0123456789abcdef0123456789abcde"));
        assert!(!key_form("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn each_code_has_a_docs_anchor_and_a_status() {
        assert_eq!(
            Code::InvalidKey.docs(),
            "https://github.com/amedina068/rustybar/blob/main/docs/ingest-v1.md#invalid_key"
        );
        assert_eq!(Code::SpoolFull.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(Code::KeyInQuery.status(), StatusCode::FORBIDDEN);
    }

    fn checked(body: &str) -> Result<Prepared, StatusCode> {
        prepare(&HeaderMap::new(), Bytes::from(body.to_owned()), &mut 0).map_err(|response| response.status())
    }

    #[test]
    fn the_shape_checks() {
        assert_eq!(checked("not json").err(), Some(StatusCode::BAD_REQUEST));
        assert_eq!(checked("[]").err(), Some(StatusCode::BAD_REQUEST));
        assert_eq!(checked(r#"{"items": []}"#).err(), Some(StatusCode::BAD_REQUEST));
        assert_eq!(checked(r#"{"items": {}}"#).err(), Some(StatusCode::BAD_REQUEST));
        assert_eq!(
            checked(r#"{"items": [{"type": "event"}]}"#).err(),
            Some(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            checked(r#"{"items": [{"data": {}}]}"#).err(),
            Some(StatusCode::BAD_REQUEST)
        );
        assert_eq!(checked(r#"{"items": [1]}"#).err(), Some(StatusCode::BAD_REQUEST));

        let prepared = checked(
            r#"{"sent_at": "2026-12-16T10:00:00Z", "sdk": {"name": "rustybar.php"}, "extra_field": 1,
               "items": [
                 {"type": "event", "id": "0F8A3C1E-6B2D-4F7A-9C1E-2D3B4A5C6D7E", "data": {"level": "error"}},
                 {"type": "check_in", "id": "7a8b9c0d-1e2f-4a3b-8c4d-5e6f7a8b9c0d", "data": {}},
                 {"type": "event", "id": "42", "data": {}},
                 {"type": "event", "data": []}
               ]}"#,
        )
        .unwrap();
        assert_eq!(prepared.batch.sent_at.as_deref(), Some("2026-12-16T10:00:00Z"));
        assert_eq!(prepared.batch.sdk, Some(json!({"name": "rustybar.php"})));
        match &prepared.items[0] {
            ItemResult::Accepted { id, data } => {
                assert_eq!(id, "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e");
                assert_eq!(&data[..], br#"{"level": "error"}"#);
            }
            ItemResult::Rejected { .. } => panic!("the first item is accepted"),
        }
        let codes: Vec<(Code, &str)> = prepared.items[1..]
            .iter()
            .map(|item| match item {
                ItemResult::Rejected { code, path, .. } => (*code, path.as_str()),
                ItemResult::Accepted { .. } => panic!("the item is rejected"),
            })
            .collect();
        assert_eq!(
            codes,
            [
                (Code::UnsupportedItemType, "/items/1/type"),
                (Code::InvalidItem, "/items/2/id"),
                (Code::InvalidItem, "/items/3/data"),
            ]
        );
    }

    #[test]
    fn more_than_100_items_are_too_many() {
        let items = vec![r#"{"type": "event", "data": {}}"#; 101].join(",");
        assert_eq!(
            checked(&format!(r#"{{"items": [{items}]}}"#)).err(),
            Some(StatusCode::BAD_REQUEST)
        );
    }

    #[test]
    fn a_large_or_wrong_sdk_is_dropped() {
        let large = "x".repeat(http::MAX_BATCH_SDK_BYTES);
        let body =
            format!(r#"{{"sdk": {{"name": "{large}"}}, "sent_at": 5, "items": [{{"type": "event", "data": {{}}}}]}}"#);
        let prepared = checked(&body).unwrap();
        assert_eq!(prepared.batch, Batch::default());
    }
}
