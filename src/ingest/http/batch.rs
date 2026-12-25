//! The route of the ingest protocol v1: `POST /api/ingest/v1/batch`. `docs/ingest-v1.md` is the
//! protocol.
//!
//! The handler runs the key checks of section 3 before it reads the body:
//!
//! 1. The router gives `404 unknown_version` to a path with another version (`unknown_version`).
//! 2. A client address over its failure limit gets `429 too_many_failures`.
//! 3. The key must be present (`401 missing_key`) and have the key form (`401 malformed_key`).
//! 4. The key must exist, have `kind = rustybar` and be active (`403 invalid_key` or
//!    `403 key_disabled`). The stored kind keeps the name of protocol 1.0. A server key is found by its digest (`project_keys::digest`), a browser
//!    key by its value.
//! 5. The scope must fit the request: a server key in the query gets `403 key_in_query`, and a
//!    server key with an `Origin` header gets `403 server_key_in_browser`. A browser key with a
//!    list of allowed origins needs an `Origin` header with an allowed origin, else
//!    `403 origin_not_allowed`. The answer to an allowed origin has that origin in
//!    `Access-Control-Allow-Origin` and `Vary: Origin`.
//! 6. The spool must have room for the project (`429 spool_full`), and the key and the project
//!    must have a token in their rate limits (`429 rate_limited`).
//!
//! A refusal at step 3 or 4 counts in the failure limit of the client address. Each early answer
//! reads and discards the body first, so that NGINX does not answer 502.
//!
//! Then the handler checks the `Content-Type` (`415 unsupported_media_type`) and the
//! `Content-Encoding` (`415 unsupported_encoding`), reads the body, decodes it on the blocking
//! threads and checks the shape of the batch. It writes one spool record for each accepted item.
//! The worker normalizes the events and writes the deploys later.
//!
//! A loop does not use the rate limit that the other issues need. After the first events of an
//! issue in a minute, the handler accepts each repeat with no token of the key and of the project,
//! and only counts it (`issue_limit`). A repeat of a browser key still takes a token of the client
//! address, or of the key and the project when the address has no bucket.
//!
//! Each refusal after the key check counts in `losses`, so the project shows it. When the handler
//! does not read the body, it cannot know the events of the batch, so the refusal counts as one.
//!
//! The item types: `event`, and `deploy` from protocol 1.2. Only a server key can send a deploy. A
//! browser key gets the item code `item_type_not_allowed`. The handler checks each deploy with
//! `ingest_core::deploy::parse`, so a deploy that breaks a rule gets `invalid_item` with the path
//! of the field.
//!
//! The rate limits of section 7: one token for each accepted item. A browser key also takes the
//! tokens of the client address (`MOTHTRAP_BROWSER_RATE_LIMIT`), because each person can copy a
//! browser key. The take is partial: the handler accepts the first items that fit, and refuses the
//! others with the item code `rate_limited`. When no item fits, the answer is `429 rate_limited`.
//!
//! The headers of section 7:
//!
//! - Each answer after the key check has `RateLimit-Limit`, `RateLimit-Remaining` and
//!   `RateLimit-Reset` of the tightest bucket. With no limit, it has none of them.
//! - Each `429` and `503` has `Retry-After`, `Mothtrap-Rate-Limits` and `Rustybar-Rate-Limits`.
//! - An answer with an `unsupported_item_type` item has a `Mothtrap-Rate-Limits` entry for one day
//!   with the reason `unsupported`, so that the SDK stops sending that type.
//!
//! A preflight (`OPTIONS`) with a browser key in the query comes to `preflight`: when the key has a
//! list of allowed origins, only an allowed origin gets the CORS headers. Each other preflight gets
//! the fixed answer of `cors.rs`.
//!
//! A `server_key_in_browser` refusal goes into the memory of the ingest (`server_key_use`), and
//! the Keys page shows it.

use std::collections::HashMap;
use std::fmt::{self, Display};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, AUTHORIZATION, ORIGIN, USER_AGENT, VARY};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::{Bytes, BytesMut};
use chrono::{DateTime, Utc};
use ingest_core::client::MAX_USER_AGENT_BYTES;
use ingest_core::deploy;
use ingest_core::limits::{MAX_EVENT_BYTES, http};
use ingest_core::model::{Endpoint, Protocol};
use ingest_core::normalize::mothtrap::Batch;
use ingest_core::normalize::{self, Received};
use ingest_core::{signature, surrogates};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Value, json};

use crate::actions::project_keys::{browser_prefix, digest, server_prefix};
use crate::ingest::AppState;
use crate::ingest::decode::DecodeError;
use crate::ingest::http::body::{self, BodyError};
use crate::ingest::http::cors;
use crate::ingest::http::issue_limit::{Plan, Signature, Signed};
use crate::ingest::http::ratelimit::{FAILURES_PER_MINUTE, Limits, Quota, Scope};
use crate::ingest::http::refusal::{
    Answers, BUSY_RETRY, Refusal, SPOOL_FULL_RETRY, UNKNOWN_ADDRESS, blocked_unread, full_unread, rate_limited,
    refuse_unread,
};
use crate::ingest::keys::{Project, Snapshot};
use crate::ingest::losses::Reason;
use crate::ingest::pipeline::spool::SpoolError;
use crate::ingest::pipeline::worker::{Meta, RecordItem, Source};
use crate::ingest::store::KeyRow;
use crate::support::crypto::constant_time_eq;

/// The highest protocol version of this server. Each answer of the v1 routes has it in the
/// `Mothtrap-Protocol` header and, until v1.0.0, in the `Rustybar-Protocol` header.
pub const PROTOCOL_VERSION: &str = "1.3";

/// The protocol header: the name of protocol 1.1 first, then the name of protocol 1.0. Each answer
/// has both until v1.0.0. A request can send either one.
pub const PROTOCOL_HEADERS: [&str; 2] = ["mothtrap-protocol", "rustybar-protocol"];

/// The rate limit header: the name of protocol 1.1 first, then the name of protocol 1.0. An answer
/// with this header has both names, with the same value, until v1.0.0.
pub const RATE_LIMITS_HEADERS: [&str; 2] = ["mothtrap-rate-limits", "rustybar-rate-limits"];

/// The page of the protocol. The `docs` URL of an error answer is this page with the anchor of
/// the error code, for example `#invalid_key`. The page is in the repo, so the URL does not
/// depend on `APP_URL`.
pub const DOCS_URL: &str = "https://github.com/amedina068/mothtrap/blob/main/docs/ingest-v1.md";

/// The item type of an event (protocol 1.0).
const EVENT_TYPE: &str = "event";

/// The item type of a deploy (protocol 1.2). Only a server key can send it.
const DEPLOY_TYPE: &str = "deploy";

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
    OriginNotAllowed,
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
    ItemTypeNotAllowed,
    ItemTooLarge,
}

impl Code {
    /// Each code of the server, for the test of the `docs` anchors.
    pub const ALL: [Code; 27] = [
        Code::InvalidJson,
        Code::InvalidBatch,
        Code::TooManyItems,
        Code::MissingKey,
        Code::MalformedKey,
        Code::InvalidKey,
        Code::KeyDisabled,
        Code::KeyInQuery,
        Code::ServerKeyInBrowser,
        Code::OriginNotAllowed,
        Code::UnknownVersion,
        Code::MethodNotAllowed,
        Code::BodyTimeout,
        Code::BodyTooLarge,
        Code::UnsupportedMediaType,
        Code::UnsupportedEncoding,
        Code::NoItemAccepted,
        Code::RateLimited,
        Code::SpoolFull,
        Code::TooManyFailures,
        Code::Busy,
        Code::InternalError,
        Code::CannotStore,
        Code::InvalidItem,
        Code::UnsupportedItemType,
        Code::ItemTypeNotAllowed,
        Code::ItemTooLarge,
    ];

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
            Code::OriginNotAllowed => "origin_not_allowed",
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
            Code::ItemTypeNotAllowed => "item_type_not_allowed",
            Code::ItemTooLarge => "item_too_large",
        }
    }

    /// The HTTP status of a batch error. An item error has the status of the batch answer.
    pub fn status(self) -> StatusCode {
        match self {
            Code::InvalidJson | Code::InvalidBatch | Code::TooManyItems => StatusCode::BAD_REQUEST,
            Code::MissingKey | Code::MalformedKey => StatusCode::UNAUTHORIZED,
            Code::InvalidKey
            | Code::KeyDisabled
            | Code::KeyInQuery
            | Code::ServerKeyInBrowser
            | Code::OriginNotAllowed => StatusCode::FORBIDDEN,
            Code::UnknownVersion => StatusCode::NOT_FOUND,
            Code::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Code::BodyTimeout => StatusCode::REQUEST_TIMEOUT,
            Code::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Code::UnsupportedMediaType | Code::UnsupportedEncoding => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Code::NoItemAccepted
            | Code::InvalidItem
            | Code::UnsupportedItemType
            | Code::ItemTypeNotAllowed
            | Code::ItemTooLarge => StatusCode::UNPROCESSABLE_ENTITY,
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
                "The key does not have the form of a Mothtrap key: mts_ or mtp_ and 32 lowercase hex characters. The keys of protocol 1.0 (rbs_ and rbp_) also work."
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
            Code::OriginNotAllowed => {
                "The origin of the request is not in the allowed origins of this browser key. Add the origin to the key on the Keys page of the project."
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
                "The item is not valid: the type is not a string, the id is not a UUID, the data is not an object, the server cannot read the data (more than 128 levels, a number that is too large, or a reserved key), or a field of a deploy breaks a rule of the protocol."
            }
            Code::UnsupportedItemType => "This server accepts only the item types event and deploy.",
            Code::ItemTypeNotAllowed => "A browser key cannot send this item type. Send a deploy with the server key.",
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

/// Adds `Mothtrap-Protocol` and `Rustybar-Protocol` to an answer.
fn with_protocol(mut response: Response) -> Response {
    for name in PROTOCOL_HEADERS {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(PROTOCOL_VERSION));
    }
    response
}

/// An error answer: the status of the code and `{"error": {"code", "message", "docs"}}`.
pub fn error(code: Code) -> Response {
    with_protocol((code.status(), axum::Json(json!({ "error": code.body() }))).into_response())
}

/// The seconds that an SDK stops sending an item type that this server does not accept.
pub const UNSUPPORTED_RETRY: u64 = 86_400;

/// The most item types in the `unsupported` entry of `Mothtrap-Rate-Limits`.
const MAX_UNSUPPORTED_TYPES: usize = 10;

/// One entry of `Mothtrap-Rate-Limits`: `<seconds>:<types>:<scope>[:<reason>]`. An empty
/// `types` means all types.
fn limit_entry(seconds: u64, types: &str, scope: &str, reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("{seconds}:{types}:{scope}:{reason}"),
        None => format!("{seconds}:{types}:{scope}"),
    }
}

/// Adds the entries to `Mothtrap-Rate-Limits` and `Rustybar-Rate-Limits`, after the entries that
/// the answer has. Both headers have the same value.
fn with_rate_limits(mut response: Response, entries: &[String]) -> Response {
    if entries.is_empty() {
        return response;
    }
    let mut value = response
        .headers()
        .get(RATE_LIMITS_HEADERS[0])
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .unwrap_or_default();
    for entry in entries {
        if !value.is_empty() {
            value.push_str(", ");
        }
        value.push_str(entry);
    }
    if let Ok(value) = HeaderValue::from_str(&value) {
        for name in RATE_LIMITS_HEADERS {
            response.headers_mut().insert(name, value.clone());
        }
    }
    response
}

/// Adds `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset` of the bucket, when the
/// answer does not have them yet.
fn with_quota(mut response: Response, quota: Option<Quota>) -> Response {
    let Some(quota) = quota else {
        return response;
    };
    let headers = response.headers_mut();
    if !headers.contains_key("ratelimit-limit") {
        headers.insert("ratelimit-limit", HeaderValue::from(quota.limit));
        headers.insert("ratelimit-remaining", HeaderValue::from(quota.remaining));
        headers.insert("ratelimit-reset", HeaderValue::from(quota.reset));
    }
    response
}

/// An error answer with `Retry-After` in whole seconds, and the same wait in
/// `Mothtrap-Rate-Limits` for all item types.
fn retry_later(code: Code, retry_after: u64, scope: &str, reason: Option<&str>) -> Response {
    let mut response = error(code);
    response
        .headers_mut()
        .insert("retry-after", HeaderValue::from(retry_after));
    with_rate_limits(response, &[limit_entry(retry_after, "", scope, reason)])
}

/// The 429 of an address over its failure limit. The tightest bucket is the bucket of the
/// address, and it has no token.
fn blocked_answer(retry_after: u64) -> Response {
    let response = retry_later(Code::TooManyFailures, retry_after, Scope::Address.name(), None);
    let bucket = Quota {
        scope: Scope::Address,
        limit: FAILURES_PER_MINUTE,
        remaining: 0,
        reset: retry_after,
    };
    with_quota(response, Some(bucket))
}

/// A `429 busy` answer: no decode slot is free.
fn busy() -> Response {
    retry_later(Code::Busy, BUSY_RETRY, "server", None)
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
        http::MAX_BATCH_BYTES,
        refusal,
    )
    .await
}

/// True when the text has the form of a key: `^(mt|rb)[sp]_[0-9a-f]{32}$`. The prefixes `rbs_`
/// and `rbp_` of protocol 1.0 work until v1.0.0.
fn key_form(key: &str) -> bool {
    let Some(prefix) = server_prefix(key).or_else(|| browser_prefix(key)) else {
        return false;
    };
    let hex = &key[prefix.len()..];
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

/// The key of a request, with the correct form.
struct PresentedKey {
    /// The value of the key in the database. The database keeps only the digest of a server key. A
    /// browser key is public and stays in clear text.
    stored: String,
    server: bool,
    in_query: bool,
}

/// The key of the header or of the query (section 3, steps 3 and 4).
fn presented_key(headers: &HeaderMap, uri: &axum::http::Uri) -> Result<PresentedKey, Refusal> {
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
    let server = server_prefix(presented).is_some();
    let stored = if server {
        digest(presented).map(|value| value.as_str().to_owned())
    } else {
        Some(presented.clone())
    };

    Ok(PresentedKey {
        stored: stored.ok_or_else(|| bad_key(Code::InvalidKey))?,
        server,
        in_query: query.is_some(),
    })
}

/// The checks of the key (section 3, step 5). A key that is not valid is a `BadKey` refusal. A
/// valid key with the wrong scope is not, because the key itself is correct. A server key from a
/// browser page goes into the memory of the ingest, for the Keys page.
fn check_key(
    state: &AppState,
    snapshot: &Snapshot,
    headers: &HeaderMap,
    presented: &PresentedKey,
) -> Result<KeyRow, Refusal> {
    let PresentedKey {
        stored,
        server,
        in_query,
    } = presented;
    let scope = if *server { "server" } else { "browser" };
    // One answer for an unknown key, a rotated key and a key of another kind or scope. Thus the
    // answer does not tell which keys exist.
    let key = snapshot
        .keys
        .get(stored)
        .filter(|key| constant_time_eq(key.public_key.as_bytes(), stored.as_bytes()))
        .filter(|key| key.kind == "rustybar" && key.scope.as_deref() == Some(scope))
        .ok_or_else(|| bad_key(Code::InvalidKey))?;
    if !key.is_active {
        return Err(bad_key(Code::KeyDisabled));
    }
    if *server && *in_query {
        return Err(Refusal::Other(error(Code::KeyInQuery)));
    }
    if *server && headers.contains_key(ORIGIN) {
        state.server_key_use().record(key.id, &key.public_key, state.now());
        return Err(Refusal::Other(error(Code::ServerKeyInBrowser)));
    }
    if !*server && allowed_origin(key, headers).is_err() {
        return Err(Refusal::Other(error(Code::OriginNotAllowed)));
    }
    Ok(key.clone())
}

/// The origin check of a browser key. `Ok(None)` when the key has no list of allowed origins.
/// `Ok(Some(origin))` when the `Origin` header has an allowed origin: the answer echoes it.
/// `Err(())` when the header is missing or has another origin.
fn allowed_origin(key: &KeyRow, headers: &HeaderMap) -> Result<Option<HeaderValue>, ()> {
    let Some(list) = &key.allowed_origins else {
        return Ok(None);
    };
    let origin = headers.get(ORIGIN).ok_or(())?;
    let text = origin.to_str().map_err(|_| ())?;
    if list.allows(text) {
        Ok(Some(origin.clone()))
    } else {
        Err(())
    }
}

/// Puts the allowed origin of the request into `Access-Control-Allow-Origin`, with
/// `Vary: Origin`. The CORS middleware keeps this value and adds `*` to each other answer.
fn with_allowed_origin(mut response: Response, origin: Option<HeaderValue>) -> Response {
    if let Some(origin) = origin {
        let headers = response.headers_mut();
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.append(VARY, HeaderValue::from_static("Origin"));
    }
    response
}

/// The active browser key of the `key` query parameter, when it has a list of allowed origins.
fn listed_browser_key<'a>(snapshot: &'a Snapshot, uri: &axum::http::Uri) -> Option<&'a KeyRow> {
    let presented = query_key(uri).filter(|key| key_form(key) && browser_prefix(key).is_some())?;
    snapshot
        .keys
        .get(&presented)
        .filter(|key| constant_time_eq(key.public_key.as_bytes(), presented.as_bytes()))
        .filter(|key| {
            key.kind == "rustybar"
                && key.scope.as_deref() == Some("browser")
                && key.is_active
                && key.allowed_origins.is_some()
        })
}

/// `OPTIONS /api/ingest/v1/batch` with a key in the query. When the query has an active browser key
/// with a list of allowed origins, only an allowed origin gets the CORS headers, and each other
/// origin gets `403 origin_not_allowed` with no `Access-Control-Allow-Origin`. Each other preflight
/// gets the fixed answer with `*`. A browser does not send `Authorization` in a preflight, so a key
/// in the header cannot change the answer.
pub fn preflight(state: &AppState, parts: &Parts) -> Response {
    let snapshot = state.keys().snapshot();
    let allow = match listed_browser_key(&snapshot, &parts.uri) {
        None => HeaderValue::from_static("*"),
        Some(key) => match allowed_origin(key, &parts.headers) {
            Ok(Some(origin)) => origin,
            Ok(None) => HeaderValue::from_static("*"),
            Err(()) => return error(Code::OriginNotAllowed),
        },
    };
    let mut response = StatusCode::NO_CONTENT.into_response();
    cors::preflight_headers(response.headers_mut(), allow);
    response
}

/// The rate limits of a key: the limit of the key, the limit of its project and, for a browser
/// key, the limit of the client address.
fn limits<'a>(state: &AppState, snapshot: &Snapshot, key: &KeyRow, client_ip: Option<&'a str>) -> Limits<'a> {
    let project_limit = state.project_limit(
        key.rate_limit_per_minute,
        snapshot.project(key.project_id).and_then(|p| p.rate_limit_per_minute),
    );
    let browser = key.scope.as_deref() == Some("browser");
    Limits {
        key: (key.id, key.rate_limit_per_minute),
        project: (key.project_id, project_limit),
        address: client_ip.filter(|_| browser).zip(state.browser_rate_limit()),
    }
}

/// The user agent of the visitor: the header of the HTTP call of a browser key. The call of a server
/// key comes from the SDK, so its header tells nothing about the visitor.
fn visitor_agent(key: &KeyRow, headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get(USER_AGENT)
        .filter(|_| key.scope.as_deref() == Some("browser"))?;
    let text = value.to_str().ok()?;
    (text.len() <= MAX_USER_AGENT_BYTES).then(|| text.to_owned())
}

/// The 429 of a full spool, or of a project with its full share of the spool.
fn full_spool(problem: &SpoolError) -> Option<Response> {
    let scope = match problem {
        SpoolError::Full => "server",
        SpoolError::ProjectFull => "project",
        SpoolError::Io(_) | SpoolError::Stopped => return None,
    };
    Some(retry_later(
        Code::SpoolFull,
        SPOOL_FULL_RETRY,
        scope,
        Some("spool_full"),
    ))
}

/// The `429 rate_limited` of a bucket with no token.
fn over_rate_limit(bucket: Quota) -> Response {
    let response = retry_later(
        Code::RateLimited,
        bucket.reset,
        bucket.scope.name(),
        Some("rate_limited"),
    );
    with_quota(response, Some(bucket))
}

/// The 503 answer when the ingest cannot write the records to the spool.
fn cannot_store(problem: &dyn Display) -> Response {
    tracing::error!(error = %problem, "The ingest cannot store the batch.");
    retry_later(Code::CannotStore, SPOOL_FULL_RETRY, "server", None)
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
        BodyError::Read => error(Code::InvalidJson),
    }
}

/// The result of one item.
enum ItemResult {
    /// An accepted item: its type, its id and the bytes of `data`. `repeat` is true for a repeat of
    /// a loop: the server counts it on its signature and does not store it.
    Accepted {
        item: RecordItem,
        id: String,
        data: Bytes,
        signature: Option<Signature>,
        repeat: bool,
    },
    /// A rejected item: the id that the SDK sent, the code and the JSON pointer of the problem.
    /// `unsupported` is the type of an `unsupported_item_type` item. `lost` is set when the item is a
    /// lost event.
    Rejected {
        id: Option<String>,
        code: Code,
        path: String,
        unsupported: Option<String>,
        lost: Option<Reason>,
    },
}

/// The batch after the decode and the shape check.
struct Prepared {
    batch: Batch,
    /// The bytes of `batch`. Each held record has its own copy.
    batch_bytes: usize,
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

/// The body with U+FFFD in place of each half of a surrogate pair. An SDK that cuts an emoji sends
/// such a half, and the worker cannot read it. A body with no half is not copied.
fn with_no_half_pairs(data: Bytes) -> Bytes {
    if surrogates::first_half(&data).is_none() {
        return data;
    }
    let mut data = BytesMut::from(data);
    surrogates::replace_halves(&mut data);
    data.freeze()
}

/// Decodes the body and checks the shape of the batch. It runs on a blocking thread. `browser` is
/// true for a browser key, which cannot send a deploy.
fn prepare(headers: &HeaderMap, raw: Bytes, decoded: &mut u64, browser: bool) -> Result<Prepared, Response> {
    let data = body::decode(headers, raw, http::MAX_BATCH_BYTES, decoded).map_err(|problem| read_error(&problem))?;
    let data = with_no_half_pairs(data);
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
    if items.len() > http::MAX_BATCH_ITEMS {
        return Err(error(Code::TooManyItems));
    }
    let items = items
        .iter()
        .enumerate()
        .map(|(index, item)| check_item(index, item, &data, browser))
        .collect::<Result<Vec<_>, _>>()?;
    let batch = batch_fields(&wire);
    let batch_bytes = [
        batch.sdk.as_ref().and(wire.sdk),
        batch.sent_at.as_ref().and(wire.sent_at),
    ]
    .into_iter()
    .flatten()
    .map(|raw| raw.get().len())
    .sum();
    Ok(Prepared {
        batch,
        batch_bytes,
        items,
    })
}

/// Checks the shape of one item. An item that is not an object, or that has no `type` or no
/// `data`, makes the whole batch `invalid_batch`. Each other problem rejects only the item.
fn check_item(index: usize, item: &RawValue, body: &Bytes, browser: bool) -> Result<ItemResult, Response> {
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
    let is_deploy = serde_json::from_str::<String>(ty.get()).is_ok_and(|ty| ty == DEPLOY_TYPE);
    let reject = |code: Code, field: &str| ItemResult::Rejected {
        id: shown_id.clone(),
        code,
        path: format!("/items/{index}/{field}"),
        unsupported: None,
        lost: (!is_deploy).then_some(if code == Code::ItemTooLarge {
            Reason::TooLarge
        } else {
            Reason::Invalid
        }),
    };

    let kind = match serde_json::from_str::<String>(ty.get()) {
        Ok(ty) if ty == EVENT_TYPE => RecordItem::Event,
        Ok(ty) if ty == DEPLOY_TYPE && browser => return Ok(reject(Code::ItemTypeNotAllowed, "type")),
        Ok(ty) if ty == DEPLOY_TYPE => RecordItem::Deploy,
        Ok(ty) => {
            return Ok(ItemResult::Rejected {
                id: shown_id.clone(),
                code: Code::UnsupportedItemType,
                path: format!("/items/{index}/type"),
                unsupported: Some(ty),
                lost: None,
            });
        }
        Err(_) => return Ok(reject(Code::InvalidItem, "type")),
    };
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
    if serde_json::from_str::<Readable>(data.get()).is_err() {
        return Ok(reject(Code::InvalidItem, "data"));
    }
    if kind == RecordItem::Deploy {
        let fields: Value = serde_json::from_str(data.get()).map_err(|_| error(Code::InvalidBatch))?;
        if let Err(deploy::Invalid(field)) = deploy::parse(&fields) {
            return Ok(reject(Code::InvalidItem, &format!("data/{field}")));
        }
    }
    Ok(ItemResult::Accepted {
        item: kind,
        id,
        data: body.slice_ref(data.get().as_bytes()),
        signature: None,
        repeat: false,
    })
}

/// JSON that the worker can read. A `RawValue` checks only the syntax. So it accepts more than 128
/// levels and the number `1e999`, and `serde_json::Value` refuses them. This type reads the text as
/// `Value` does, and keeps nothing.
struct Readable;

/// The key of an object. `serde_json` uses `RAW_VALUE` for its own data, so it cannot read an object
/// that starts with this key. The parse of the full batch then fails, and the answer is
/// `invalid_json`. A database can sort the keys, so this type refuses the key in each place.
struct ReadableKey;

const RAW_VALUE: &str = "$serde_json::private::RawValue";

impl<'de> Deserialize<'de> for ReadableKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(Self)
    }
}

impl Visitor<'_> for ReadableKey {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a key")
    }

    fn visit_str<E: serde::de::Error>(self, key: &str) -> Result<Self, E> {
        if key == RAW_VALUE {
            return Err(E::custom("a key that the server uses"));
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for Readable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for Readable {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self, A::Error> {
        while items.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Self, A::Error> {
        while fields.next_entry::<ReadableKey, Self>()?.is_some() {}
        Ok(self)
    }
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
            ItemResult::Rejected { id, code, path, .. } => json!({
                "id": id,
                "status": "rejected",
                "error": { "code": code.as_str(), "message": item_message(*code), "path": path },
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

/// The text of an item error for people. An item over the rate limit is final: the answer has no
/// `Retry-After` for it, so its text is not the text of the batch error.
fn item_message(code: Code) -> &'static str {
    if code == Code::RateLimited {
        "The batch has more events than the rate limit allows now. The server accepted the first events and refused this one."
    } else {
        code.message()
    }
}

/// True when the text has the form of an item type of the protocol: `^[a-z][a-z0-9_]{0,31}$`.
fn type_form(ty: &str) -> bool {
    ty.len() <= 32
        && ty.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase())
        && ty
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// The `Mothtrap-Rate-Limits` entry of the item types that this server does not accept: the
/// SDK stops sending them for one day. Only a type with the form of a protocol type goes into the
/// header, so the header never holds other text of the request.
fn unsupported_entry(items: &[ItemResult]) -> Vec<String> {
    let mut types: Vec<&str> = Vec::new();
    for item in items {
        if let ItemResult::Rejected {
            unsupported: Some(ty), ..
        } = item
            && type_form(ty)
            && !types.contains(&ty.as_str())
            && types.len() < MAX_UNSUPPORTED_TYPES
        {
            types.push(ty);
        }
    }
    if types.is_empty() {
        return Vec::new();
    }
    vec![limit_entry(
        UNSUPPORTED_RETRY,
        &types.join(";"),
        "server",
        Some("unsupported"),
    )]
}

/// The loss of an event over the limit of a bucket.
fn limit_reason(scope: Scope) -> Reason {
    match scope {
        Scope::Key => Reason::KeyLimit,
        Scope::Project => Reason::ProjectLimit,
        Scope::Address => Reason::AddressLimit,
    }
}

/// The tokens that the items of a batch got: a count, and the bucket that refused the others.
struct Tokens {
    count: usize,
    reason: Option<Reason>,
}

impl Tokens {
    fn of(taken: &Result<(u32, Option<Quota>), Quota>) -> Self {
        let (count, bucket) = match taken {
            Ok((count, bucket)) => (*count, *bucket),
            Err(bucket) => (0, Some(*bucket)),
        };
        Self {
            count: usize::try_from(count).unwrap_or(usize::MAX),
            reason: bucket.map(|bucket| limit_reason(bucket.scope)),
        }
    }
}

/// The issue limit of a batch: the limit and the repeats that the limiter found.
struct IssueLimit {
    limit: i64,
    plan: Plan,
}

/// Refuses the accepted items that got no token with the item code `rate_limited`. `usual` has the
/// tokens of the items that go into the spool, and `repeats` has the tokens of the repeats.
///
/// A repeat is only a count on its issue. When the events before it got no token, its issue can be
/// new, so the repeat is refused too.
fn refuse_over_limit(items: &mut [ItemResult], usual: &Tokens, repeats: &Tokens, issue: Option<&IssueLimit>) {
    let (mut usual_seen, mut repeats_seen) = (0, 0);
    let mut granted: HashMap<Signature, i64> = HashMap::new();
    for (index, item) in items.iter_mut().enumerate() {
        let ItemResult::Accepted { signature, repeat, .. } = item else {
            continue;
        };
        let refused = if *repeat {
            repeats_seen += 1;
            let known = signature.zip(issue).is_some_and(|(signature, issue)| {
                let granted = granted.get(&signature).copied().unwrap_or(0);
                issue.plan.seen(signature) + granted >= issue.limit
            });
            match (repeats_seen > repeats.count, known) {
                (true, _) => Some(repeats.reason),
                (false, false) => Some(usual.reason),
                (false, true) => None,
            }
        } else {
            usual_seen += 1;
            if usual_seen <= usual.count {
                if let Some(signature) = signature {
                    *granted.entry(*signature).or_default() += 1;
                }
                None
            } else {
                Some(usual.reason)
            }
        };
        if let Some(reason) = refused {
            refuse_item(index, item, reason);
        }
    }
}

/// The facts of a request that the signature of its events needs.
struct Signer {
    state: AppState,
    project: Arc<Project>,
    /// The limit for each issue.
    limit: i64,
    /// The id of the key and its rate limit.
    key: (i64, Option<i64>),
    /// The rate limit of the project.
    project_limit: Option<i64>,
    /// The rate limit of the client address, for a browser key.
    address_limit: Option<i64>,
    browser: bool,
    client_ip: Option<String>,
    user_agent: Option<String>,
}

impl Signer {
    /// Gives the events of the batch their signature. It runs on the blocking thread of the decode.
    ///
    /// The work of a signature has these limits:
    ///
    /// - An event of a project with fewer events than the limit in this minute cannot be a repeat, so
    ///   it gets no signature.
    /// - Each event of a browser key needs a token, a repeat too. So the events over the free tokens
    ///   are refused here, before the work.
    /// - Over the budget of the key (`SignBudget`), an event gets no signature.
    fn sign(&self, batch: &Batch, items: &mut [ItemResult]) {
        let now = self.state.now();
        if self.browser
            && let Some(bucket) = self.state.limiter().page_quota(&self.limits(), now)
        {
            refuse_over_quota(items, bucket);
        }
        let mut events: Vec<_> = items
            .iter_mut()
            .filter_map(|item| match item {
                ItemResult::Accepted {
                    item: RecordItem::Event,
                    id,
                    data,
                    signature,
                    ..
                } => Some((id, data, signature)),
                _ => None,
            })
            .collect();
        let limiter = self.state.issue_limiter();
        let before = limiter.count_project(self.project.id, events.len(), now);
        let first = usize::try_from(self.limit.saturating_sub(before)).unwrap_or(0);
        for (id, data, signature) in events.iter_mut().skip(first) {
            let sign = || {
                let received = Received {
                    event_id: id.clone(),
                    received_at: now,
                    client_ip: self.client_ip.clone(),
                    user_agent: self.user_agent.clone(),
                    endpoint: Endpoint::Batch,
                };
                signature::sign(data, batch, &received, &self.project.scrubber)
            };
            let Some(signed) = self.state.sign_budget().run(self.key.0, self.state.now(), sign) else {
                break;
            };
            **signature = signed.map(|signature| limiter.signature(self.project.id, self.key.0, &signature));
        }
    }

    fn limits(&self) -> Limits<'_> {
        Limits {
            key: self.key,
            project: (self.project.id, self.project_limit),
            address: self.client_ip.as_deref().zip(self.address_limit),
        }
    }
}

/// Refuses the accepted items after the free tokens of the bucket. One item always stays: the take
/// gives the answer of an empty bucket.
fn refuse_over_quota(items: &mut [ItemResult], bucket: Quota) {
    let free = usize::try_from(bucket.remaining).unwrap_or(usize::MAX).max(1);
    let accepted = items
        .iter_mut()
        .enumerate()
        .filter(|(_, item)| matches!(item, ItemResult::Accepted { .. }));
    for (index, item) in accepted.skip(free) {
        refuse_item(index, item, Some(limit_reason(bucket.scope)));
    }
}

/// Changes an accepted item to the rejection `rate_limited`. `reason` is the bucket with no token.
fn refuse_item(index: usize, item: &mut ItemResult, reason: Option<Reason>) {
    let ItemResult::Accepted { id, item: kind, .. } = item else {
        return;
    };
    *item = ItemResult::Rejected {
        id: Some(std::mem::take(id)),
        code: Code::RateLimited,
        path: format!("/items/{index}"),
        unsupported: None,
        lost: reason.filter(|_| *kind == RecordItem::Event),
    };
}

/// Marks the repeats of the batch. Returns their count and the plan of the limiter.
fn mark_repeats(
    state: &AppState,
    project_id: i64,
    items: &mut [ItemResult],
    batch_bytes: usize,
    user_agent: Option<&str>,
    limit: Option<i64>,
    now: DateTime<Utc>,
) -> (usize, Option<IssueLimit>) {
    let Some(limit) = limit else { return (0, None) };
    let events: Vec<Option<Signed>> = items
        .iter()
        .map(|item| match item {
            ItemResult::Accepted {
                signature: Some(signature),
                data,
                ..
            } => Some(Signed {
                signature: *signature,
                size: held_size(data, batch_bytes, user_agent),
            }),
            _ => None,
        })
        .collect();
    if events.iter().all(Option::is_none) {
        return (0, None);
    }
    let plan = state.issue_limiter().plan(project_id, limit, &events, now);
    for (item, is_repeat) in items.iter_mut().zip(&plan.repeats) {
        if let ItemResult::Accepted { repeat, .. } = item {
            *repeat = *is_repeat;
        }
    }
    let repeats = plan.repeats.iter().filter(|repeat| **repeat).count();
    (repeats, Some(IssueLimit { limit, plan }))
}

/// The bytes of a held record: the event, the fields of the batch, the user agent of the visitor and
/// the other fields of the meta.
fn held_size(data: &Bytes, batch_bytes: usize, user_agent: Option<&str>) -> usize {
    const META_BYTES: usize = 512;
    data.len() + batch_bytes + user_agent.map_or(0, str::len) + META_BYTES
}

/// Counts the rejected events of the batch as lost.
fn lose_items(state: &AppState, project_id: i64, items: &[ItemResult]) {
    for item in items {
        if let ItemResult::Rejected { lost: Some(reason), .. } = item {
            state.losses().add(project_id, *reason, 1, state.now());
        }
    }
}

/// The loss of a body that the server cannot read.
fn refusal_reason(response: &Response) -> Reason {
    if response.status() == StatusCode::PAYLOAD_TOO_LARGE {
        Reason::TooLarge
    } else {
        Reason::Invalid
    }
}

/// `POST /api/ingest/v1/batch`
pub async fn batch(state: &AppState, request: Request, client_ip: Option<String>) -> Response {
    let address = client_ip.as_deref().unwrap_or(UNKNOWN_ADDRESS);
    let (parts, body) = request.into_parts();
    let limit = http::MAX_BATCH_BYTES;

    if parts.method == Method::OPTIONS {
        return preflight(state, &parts);
    }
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
    let presented = match presented_key(&parts.headers, &parts.uri) {
        Ok(presented) => presented,
        Err(refusal) => return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await,
    };
    let snapshot: Arc<Snapshot> = state
        .keys()
        .snapshot_with(&presented.stored, address, state.now())
        .await;
    let key = match check_key(state, &snapshot, &parts.headers, &presented) {
        Ok(key) => key,
        Err(refusal) => return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await,
    };
    let echo = allowed_origin(&key, &parts.headers).ok().flatten();
    let limits = limits(state, &snapshot, &key, client_ip.as_deref());
    let signer = snapshot.project(key.project_id).and_then(|project| {
        Some(Signer {
            state: state.clone(),
            limit: project.issue_limit_per_minute?,
            project: Arc::clone(project),
            key: limits.key,
            project_limit: limits.project.1,
            address_limit: limits.address.map(|(_, limit)| limit),
            browser: key.scope.as_deref() == Some("browser"),
            client_ip: client_ip.clone(),
            user_agent: visitor_agent(&key, &parts.headers),
        })
    });
    let response = after_key_check(state, &parts, body, &key, &limits, signer, client_ip.as_deref()).await;
    // Each answer after the key check has the state of the tightest bucket.
    let response = with_quota(response, state.limiter().quota(&limits, state.now()));
    with_allowed_origin(response, echo)
}

/// The steps after the key check: the spool and the rate limits, the body, the items and the
/// spool records.
async fn after_key_check(
    state: &AppState,
    parts: &Parts,
    body: Body,
    key: &KeyRow,
    limits: &Limits<'_>,
    signer: Option<Signer>,
    client_ip: Option<&str>,
) -> Response {
    let address = client_ip.unwrap_or(UNKNOWN_ADDRESS);
    let limit = http::MAX_BATCH_BYTES;
    let lose = |reason: Reason, events: usize| state.losses().add(key.project_id, reason, events, state.now());
    // Step 6: the spool and the rate limits, before the read. The peek takes no token.
    if let Some(answer) = state.spool().room(key.project_id).err().as_ref().and_then(full_spool) {
        lose(Reason::ServerBusy, 1);
        return full_unread(state, &ANSWERS, body, limit, answer).await;
    }
    if let Some(bucket) = state.limiter().quota(limits, state.now())
        && bucket.remaining == 0
    {
        lose(limit_reason(bucket.scope), 1);
        return full_unread(state, &ANSWERS, body, limit, over_rate_limit(bucket)).await;
    }
    // The headers of the body, before the read.
    if !media_type_ok(&parts.headers) {
        lose(Reason::Invalid, 1);
        let refusal = Refusal::Other(error(Code::UnsupportedMediaType));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }
    if let Err(problem) = body::check_encoding(&parts.headers) {
        lose(Reason::Invalid, 1);
        let refusal = Refusal::Other(read_error(&problem));
        return refuse_unread(state, &ANSWERS, address, body, limit, refusal).await;
    }

    let raw = match body::read(body, limit, state.body_timeout()).await {
        Ok(raw) => raw,
        Err(problem) => {
            let response = read_error(&problem);
            // A client that stopped in the middle of the body is not a fault of the event.
            if !matches!(problem, BodyError::Read | BodyError::Timeout) {
                lose(refusal_reason(&response), 1);
            }
            return response;
        }
    };
    let headers = parts.headers.clone();
    let browser = key.scope.as_deref() == Some("browser");
    let issue_limit = signer.as_ref().map(|signer| signer.limit);
    let (prepared, decoded) = match state
        .decode_slots()
        .run(key.project_id, move || {
            let mut decoded = 0;
            let mut prepared = prepare(&headers, raw, &mut decoded, browser);
            if let (Some(signer), Ok(prepared)) = (&signer, &mut prepared) {
                signer.sign(&prepared.batch, &mut prepared.items);
            }
            (prepared, decoded)
        })
        .await
    {
        Ok(result) => result,
        Err(DecodeError::Busy) => {
            lose(Reason::ServerBusy, 1);
            return rate_limited(state, busy());
        }
        Err(DecodeError::Failed) => {
            lose(Reason::NotStored, 1);
            return error(Code::InternalError);
        }
    };
    let now = state.now();
    state.metrics().decoded_bytes.add(decoded, &now);
    let Prepared {
        batch,
        batch_bytes,
        mut items,
    } = match prepared {
        Ok(prepared) => prepared,
        Err(response) => {
            lose(refusal_reason(&response), 1);
            return response;
        }
    };
    let unsupported = unsupported_entry(&items);
    let events = items
        .iter()
        .filter(|item| matches!(item, ItemResult::Accepted { .. }))
        .count();

    if events == 0 {
        lose_items(state, key.project_id, &items);
        state.metrics().items_dropped.add(items.len() as u64, &now);
        state.keys().mark_used(key.id, now);
        let (_, mut answer) = summary(key.project_id, &items);
        answer["error"] = Code::NoItemAccepted.body();
        let response = with_protocol((StatusCode::UNPROCESSABLE_ENTITY, axum::Json(answer)).into_response());
        return with_rate_limits(response, &unsupported);
    }

    let user_agent = visitor_agent(key, &parts.headers);
    let agent = user_agent.as_deref();
    let (repeats, issue) = mark_repeats(state, key.project_id, &mut items, batch_bytes, agent, issue_limit, now);
    // The partial take: the first events that fit are accepted, the others are refused. A repeat
    // takes no token of the key and of the project.
    let tokens = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let usual = match events - repeats {
        0 => Ok((0, None)),
        count => state.limiter().take(limits, tokens(count), now),
    };
    let repeated = match repeats {
        0 => Ok((0, None)),
        count => state.limiter().take_repeats(limits, browser, tokens(count), now),
    };
    refuse_over_limit(&mut items, &Tokens::of(&usual), &Tokens::of(&repeated), issue.as_ref());
    lose_items(state, key.project_id, &items);
    let (accepted, answer) = summary(key.project_id, &items);
    let (bucket, refused) = match (&usual, &repeated) {
        (Ok((_, bucket)), Ok(_)) => (*bucket, None),
        (Ok((_, bucket)), Err(refused)) => (*bucket, Some(*refused)),
        (Err(refused), _) => (Some(*refused), Some(*refused)),
    };
    if accepted == 0
        && let Some(bucket) = refused
    {
        state.metrics().items_dropped.add((items.len() - events) as u64, &now);
        return rate_limited(state, with_rate_limits(over_rate_limit(bucket), &unsupported));
    }
    state.metrics().items_dropped.add((items.len() - accepted) as u64, &now);

    let source = Source {
        protocol: Protocol::Rustybar,
        endpoint: Endpoint::Batch,
        project_id: key.project_id,
        key_id: key.id,
        browser,
    };
    let meta = |id: String| Meta {
        user_agent: user_agent.clone(),
        ..Meta::new(&source, id, &now, client_ip.map(str::to_owned))
    };
    let mut held = Vec::new();
    let mut counted = Vec::new();
    let mut accepted_events = 0;
    let records = items
        .into_iter()
        .filter_map(|item| match item {
            ItemResult::Accepted {
                item: RecordItem::Event,
                id,
                data,
                signature,
                repeat,
            } => {
                accepted_events += 1;
                match signature {
                    Some(signature) if repeat => {
                        held.push((signature, id, data));
                        return None;
                    }
                    signature => counted.extend(signature),
                }
                Some(meta(id).with_batch(batch.clone()).record(&data))
            }
            ItemResult::Accepted {
                item: RecordItem::Deploy,
                id,
                data,
                ..
            } => Some(meta(id).deploy().record(&data)),
            ItemResult::Rejected { .. } => None,
        })
        .collect::<serde_json::Result<Vec<_>>>();
    let records = match records {
        Ok(records) => records,
        Err(problem) => {
            lose(Reason::NotStored, accepted_events);
            return cannot_store(&problem);
        }
    };
    let written = if records.is_empty() {
        Ok(())
    } else {
        state.spool().append(key.project_id, records).await
    };
    match written {
        Ok(()) => {
            // After the append: when the spool refuses the batch, the SDK sends the events again.
            let limiter = state.issue_limiter();
            limiter.count(key.project_id, counted, now);
            let received_at = ingest_core::time::to_model(&now);
            for (signature, id, data) in held {
                limiter.hold(signature, &id, &received_at, || {
                    // A copy: a slice keeps the whole body of the request in memory.
                    let size = held_size(&data, batch_bytes, agent);
                    (meta(id.clone()).with_batch(batch.clone()), data.to_vec(), size)
                });
            }
            state.metrics().accepted.add(accepted as u64, &now);
            state.keys().mark_used(key.id, now);
            let response = with_protocol((StatusCode::ACCEPTED, axum::Json(answer)).into_response());
            with_rate_limits(with_quota(response, bucket), &unsupported)
        }
        Err(problem) => match full_spool(&problem) {
            Some(answer) => {
                lose(Reason::ServerBusy, accepted_events);
                rate_limited(state, answer)
            }
            None => {
                lose(Reason::NotStored, accepted_events);
                cannot_store(&problem)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory limit of the held events counts this size.
    #[test]
    fn the_size_of_a_held_event_has_its_user_agent() {
        let data = Bytes::from_static(b"{}");
        let agent = "a".repeat(MAX_USER_AGENT_BYTES);
        let without = held_size(&data, 100, None);

        assert_eq!(held_size(&data, 100, Some(&agent)), without + MAX_USER_AGENT_BYTES);
    }

    #[test]
    fn the_key_form() {
        assert!(key_form("mts_0123456789abcdef0123456789abcdef"));
        assert!(key_form("mtp_0123456789abcdef0123456789abcdef"));
        assert!(key_form("rbs_0123456789abcdef0123456789abcdef"));
        assert!(key_form("rbp_0123456789abcdef0123456789abcdef"));
        assert!(!key_form("mts_0123456789ABCDEF0123456789abcdef"));
        assert!(!key_form("mtx_0123456789abcdef0123456789abcdef"));
        assert!(!key_form("rbs_0123456789ABCDEF0123456789abcdef"));
        assert!(!key_form("rbx_0123456789abcdef0123456789abcdef"));
        assert!(!key_form("rbs_0123456789abcdef0123456789abcde"));
        assert!(!key_form("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn each_code_has_a_docs_anchor_and_a_status() {
        assert_eq!(
            Code::InvalidKey.docs(),
            "https://github.com/amedina068/mothtrap/blob/main/docs/ingest-v1.md#invalid_key"
        );
        assert_eq!(Code::SpoolFull.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(Code::KeyInQuery.status(), StatusCode::FORBIDDEN);
    }

    /// Each code of the server has an anchor in `docs/ingest-v1.md`, so the `docs` URL of each
    /// error answer opens the row of its code.
    #[test]
    fn the_docs_url_of_each_code_points_to_an_anchor_of_the_protocol_page() {
        // A new code that is not in `Code::ALL` stops the build here.
        fn listed(code: Code) -> bool {
            match code {
                Code::InvalidJson
                | Code::InvalidBatch
                | Code::TooManyItems
                | Code::MissingKey
                | Code::MalformedKey
                | Code::InvalidKey
                | Code::KeyDisabled
                | Code::KeyInQuery
                | Code::ServerKeyInBrowser
                | Code::OriginNotAllowed
                | Code::UnknownVersion
                | Code::MethodNotAllowed
                | Code::BodyTimeout
                | Code::BodyTooLarge
                | Code::UnsupportedMediaType
                | Code::UnsupportedEncoding
                | Code::NoItemAccepted
                | Code::RateLimited
                | Code::SpoolFull
                | Code::TooManyFailures
                | Code::Busy
                | Code::InternalError
                | Code::CannotStore
                | Code::InvalidItem
                | Code::UnsupportedItemType
                | Code::ItemTypeNotAllowed
                | Code::ItemTooLarge => Code::ALL.contains(&code),
            }
        }

        // The test reads this file, so the URL must name it.
        assert!(DOCS_URL.ends_with("/blob/main/docs/ingest-v1.md"));
        let page = include_str!("../../../docs/ingest-v1.md");

        for code in Code::ALL {
            assert!(listed(code));
            let anchor = code
                .docs()
                .strip_prefix(&format!("{DOCS_URL}#"))
                .map(str::to_owned)
                .expect("the docs URL is the protocol page with an anchor");
            assert_eq!(anchor, code.as_str());
            assert!(
                page.contains(&format!("<a id=\"{anchor}\"></a>`{anchor}`")),
                "docs/ingest-v1.md has no anchor for {anchor}"
            );
        }
    }

    fn checked(body: &str) -> Result<Prepared, StatusCode> {
        prepare(&HeaderMap::new(), Bytes::from(body.to_owned()), &mut 0, false).map_err(|response| response.status())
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
            ItemResult::Accepted { id, data, .. } => {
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
