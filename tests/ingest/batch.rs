//! The route of the ingest protocol v1: `POST /api/ingest/v1/batch` (`docs/ingest-v1.md`). The
//! key checks, each error code, CORS, the spool record and the way from a batch to the issue list
//! of the dashboard.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::io::Write;
use std::time::Duration;

use crate::ingest_support::*;
use app::actions::project_keys::digest;
use app::ingest::pipeline::worker::{RECORD_VERSION, split_record};
use app::models::ProjectId;
use app::queries::issue_list;
use app::queries::issue_search::{IssueFilters, QueryParams};
use app::services::server_key_in_browser::{self, BrowserUse};
use app::support::event_payload;
use axum::body::Body;
use axum::http::Request;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const URI: &str = "/api/ingest/v1/batch";
/// The server key of project 1. The database keeps only its digest.
const SERVER_KEY: &str = "mts_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b";
/// The browser key of project 1.
const BROWSER_KEY: &str = "mtp_9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b";
/// A server key of project 1 that is not active.
const DISABLED_SERVER_KEY: &str = "mts_00000000000000000000000000000000";
/// A key with the correct form that no project has.
const UNKNOWN_KEY: &str = "mts_ffffffffffffffffffffffffffffffff";
const EVENT_ID: &str = "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e";
const DOCS: &str = "https://github.com/amedina068/mothtrap/blob/main/docs/ingest-v1.md";

/// Adds the keys of project 1 and loads the key cache. The stored kind of a key keeps the name of
/// v0.4.0: `rustybar`.
async fn with_keys(laravel: &Application) -> TestApp {
    let app = TestApp::new(laravel).await;
    let at = "'2026-12-11 09:00:00'";
    let server = digest(SERVER_KEY).unwrap();
    let disabled = digest(DISABLED_SERVER_KEY).unwrap();
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Server key', 'rustybar', '{}', 'server', true, {at}, {at}),
        (1, 'Browser key', 'rustybar', '{BROWSER_KEY}', 'browser', true, {at}, {at}),
        (1, 'Old server key', 'rustybar', '{}', 'server', false, {at}, {at})",
        server.as_str(),
        disabled.as_str(),
    ))
    .await;
    app.reload().await;
    app
}

fn event(id: &str, message: &str) -> Value {
    json!({
        "type": "event",
        "id": id,
        "data": {
            "timestamp": "2026-12-11T09:59:59.500Z",
            "level": "error",
            "platform": "php",
            "release": "shop@2.4.0",
            "environment": "production",
            "exceptions": [{
                "type": "RuntimeException",
                "message": message,
                "mechanism": {"type": "laravel.exception_handler", "handled": false},
                "frames": [
                    {"function": "App\\Services\\Payments::charge", "file": "app/Services/Payments.php",
                     "abs_path": "/var/www/shop/app/Services/Payments.php", "line": 44},
                    {"function": "Illuminate\\Routing\\ControllerDispatcher::dispatch",
                     "abs_path": "/var/www/shop/vendor/laravel/framework/src/Illuminate/Routing/ControllerDispatcher.php",
                     "line": 46}
                ]
            }],
            "extra": {"order": 77, "password": "hunter2"}
        }
    })
}

fn batch_of(items: &[Value]) -> Value {
    json!({
        "sent_at": "2026-12-11T09:59:59.900Z",
        "sdk": {"name": "mothtrap.php.laravel", "version": "1.0.0"},
        "items": items,
    })
}

fn one_event() -> Value {
    batch_of(&[event(EVENT_ID, "Card declined")])
}

fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

/// A request with the server key in the `Authorization` header.
fn server_post(body: &Value) -> Request<Body> {
    post_with(
        URI,
        &[
            ("content-type", "application/json"),
            ("authorization", &bearer(SERVER_KEY)),
        ],
        serde_json::to_vec(body).unwrap(),
    )
}

/// A key case: the name, the URI, the headers, the status and the code.
type KeyCase<'a> = (&'a str, String, Vec<(&'a str, String)>, StatusCode, &'a str);
/// A body case: the name, the headers, the body, the status and the code.
type BodyCase<'a> = (&'a str, Vec<(&'a str, &'a str)>, Vec<u8>, StatusCode, &'a str);

/// Checks the status and the error body of an answer.
fn assert_error(answer: &Answer, status: StatusCode, code: &str) {
    assert_eq!(answer.status, status, "{code}: {}", answer.text);
    assert_eq!(answer.json["error"]["code"], code, "{}", answer.text);
    assert_eq!(answer.json["error"]["docs"], format!("{DOCS}#{code}"));
    assert!(
        answer.json["error"]["message"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert_protocol(answer);
}

/// Each answer has `Mothtrap-Protocol`, and `Rustybar-Protocol` of v0.4.0 with the same value.
fn assert_protocol(answer: &Answer) {
    assert_eq!(answer.header("mothtrap-protocol"), Some("1.4"), "{}", answer.text);
    assert_eq!(answer.header("rustybar-protocol"), Some("1.4"), "{}", answer.text);
}

/// `Mothtrap-Rate-Limits` of an answer. `Rustybar-Rate-Limits` of v0.4.0 has the same value.
fn rate_limits(answer: &Answer) -> Option<&str> {
    assert_eq!(
        answer.header("rustybar-rate-limits"),
        answer.header("mothtrap-rate-limits")
    );
    answer.header("mothtrap-rate-limits")
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// The spool records of the test app. A segment file holds frames of
/// `[length: u32 LE][CRC-32: u32 LE][record]`, and a record starts with its meta line `{"v":`.
fn spool_records(app: &TestApp) -> Vec<Vec<u8>> {
    let mut records = Vec::new();
    for entry in std::fs::read_dir(app.spool_dir()).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let mut at = 0;
        while let Some(found) = bytes[at..].windows(5).position(|window| window == b"{\"v\":") {
            let start = at + found;
            let length = u32::from_le_bytes(bytes[start - 8..start - 4].try_into().unwrap()) as usize;
            records.push(bytes[start..start + length].to_vec());
            at = start + length;
        }
    }
    records
}

// ---- The way to the dashboard ----

/// A small upload can have hundreds of thousands of values. The server stores the first items of each
/// list and says how many values it did not store. A read of the event has the same number.
#[laravel::test]
async fn an_event_with_very_many_values_is_stored_in_part(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let mut batch = one_event();
    batch["items"][0]["data"]["extra"] = json!({ "numbers": vec![1; 400_000], "password": "hunter2" });

    let answer = app.send(server_post(&batch)).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(app.process().await, 1);

    let payload = app.payload(EVENT_ID).await;
    assert_eq!(payload["contexts"]["mothtrap"]["values_omitted"], 390_000);
    assert_eq!(payload["extra"]["numbers"].as_array().unwrap().len(), 10_001);
    assert_eq!(payload["extra"]["numbers"][10_000], "390000 more items are not shown");
    assert_eq!(payload["extra"]["password"], "[Filtered]");
    let (_, omitted) = event_payload::decode_with_omitted(&event_payload::encode(&payload)).unwrap();
    assert_eq!(omitted, 390_000);
}

#[laravel::test]
async fn a_server_key_batch_shows_in_the_issue_list(laravel: Application) {
    let mut app = with_keys(&laravel).await;

    let answer = app.send(server_post(&one_event())).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_protocol(&answer);
    assert_eq!(
        answer.json,
        json!({
            "protocol": "1.4",
            "project_id": 1,
            "accepted": 1,
            "rejected": 0,
            "items": [{"id": EVENT_ID, "status": "accepted"}],
        })
    );
    assert_eq!(app.process().await, 1);

    let payload = app.payload(EVENT_ID).await;
    assert_eq!(payload["source"], json!({"protocol": "rustybar", "endpoint": "batch"}));
    assert_eq!(
        payload["sdk"],
        json!({"name": "mothtrap.php.laravel", "version": "1.0.0"})
    );
    assert_eq!(payload["release"], "shop@2.4.0");
    let exception = &payload["exception"]["values"][0];
    assert_eq!(exception["type"], "RuntimeException");
    assert_eq!(exception["value"], "Card declined");
    // The SDK sends the frames newest first. The model keeps them oldest first.
    let frames = exception["stacktrace"]["frames"].as_array().unwrap();
    assert_eq!(frames[1]["function"], "App\\Services\\Payments::charge");
    assert_eq!(frames[1]["in_app"], true);
    assert_eq!(frames[0]["in_app"], false);
    // The PII rules run on a v1 event as on the other events.
    assert_eq!(payload["extra"], json!({"order": 77, "password": "[Filtered]"}));

    let filters = IssueFilters::from_params(&QueryParams::parse(None)).unwrap();
    let page = issue_list::rows(ProjectId::new(1), &filters, 1).await.unwrap();
    let rows = page["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["title"], "RuntimeException: Card declined");
    assert_eq!(rows[0]["level"], "error");
    assert_eq!(rows[0]["times_seen"], 1);
}

#[laravel::test]
async fn a_batch_writes_one_event_for_each_event_item(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let ids = [
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
        "33333333-3333-4333-8333-333333333333",
    ];
    let batch = || batch_of(&ids.map(|id| event(id, "Card declined")));

    let answer = app.send(server_post(&batch())).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 3);
    assert_eq!(app.state.spool().pending(), 3);
    assert_eq!(app.process().await, 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM events WHERE project_id = 1").await, 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues WHERE project_id = 1").await, 1);

    // A retry of the same batch is accepted again, and the worker drops the duplicates.
    let answer = app.send(server_post(&batch())).await;
    assert_eq!(answer.json["accepted"], 3);
    app.process().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM events WHERE project_id = 1").await, 3);
}

#[laravel::test]
async fn the_smallest_batch_of_the_protocol_works(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let body = r#"{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Hello from curl"}}}]}"#;

    // The path also works with an end slash.
    let answer = app
        .send(post_with(
            "/api/ingest/v1/batch/",
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(SERVER_KEY)),
            ],
            body,
        ))
        .await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    let id = answer.json["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(ingest_core::normalize::uuid(&id).as_deref(), Some(id.as_str()));
    app.process().await;
    let payload = app.payload(&id).await;
    assert_eq!(payload["message"]["formatted"], "Hello from curl");
    assert_eq!(payload["platform"], "other");
    assert_eq!(payload["timestamp"], "2026-12-11T10:00:00.000000Z");
}

#[laravel::test]
async fn a_gzip_batch_is_decoded(laravel: Application) {
    let app = with_keys(&laravel).await;
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("content-encoding", "gzip"),
                ("authorization", &bearer(SERVER_KEY)),
            ],
            gzip(&serde_json::to_vec(&one_event()).unwrap()),
        ))
        .await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
}

/// An SDK that cuts a text in the middle of an emoji sends half of a surrogate pair. The worker
/// dropped such an event after the answer `202`.
#[laravel::test]
async fn an_event_with_half_of_an_emoji_is_stored(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let id = new_id();
    let body = r#"{"sdk":{"name":"js\udc00","version":"1"},"items":[{"id":"ID","type":"event","data":{
            "level": "error",
            "message": {"formatted": "Jos\u00e9 \ud83d"},
            "extra": {"cut\uD83D": "\ude00 end", "pair": "\ud83d\ude00", "text": "\\ud83d"}
        }}]}"#
        .replace("ID", &id);
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(SERVER_KEY)),
            ],
            body.into_bytes(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    app.process().await;

    let stored = app.payload(&id).await;
    assert_eq!(stored["message"]["formatted"], "Jos\u{e9} \u{fffd}");
    assert_eq!(stored["sdk"]["name"], "js\u{fffd}");
    assert_eq!(
        stored["extra"],
        json!({"cut\u{fffd}": "\u{fffd} end", "pair": "\u{1f600}", "text": "\\ud83d"})
    );
}

#[laravel::test]
async fn the_spool_record_has_version_2_with_the_batch_fields(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    app.send(server_post(&one_event())).await;

    let records = spool_records(&app);
    assert_eq!(records.len(), 1);
    let (meta, data) = split_record(&records[0]).expect("a spool record");

    // An event record keeps version 2. Only a deploy record has version 3 (`tests/ingest/deploys.rs`).
    assert_eq!(RECORD_VERSION, 3);
    assert_eq!(meta.v, 2);
    assert_eq!(meta.event_id, EVENT_ID);
    assert_eq!(meta.project_id, 1);
    assert_eq!(
        meta.sdk,
        Some(json!({"name": "mothtrap.php.laravel", "version": "1.0.0"}))
    );
    assert_eq!(meta.sent_at.as_deref(), Some("2026-12-11T09:59:59.900Z"));
    let line = &records[0][..records[0].iter().position(|b| *b == b'\n').unwrap()];
    let line: Value = serde_json::from_slice(line).unwrap();
    assert_eq!(line["protocol"], "rustybar");
    assert_eq!(line["endpoint"], "batch");
    // The record keeps the `data` of the item as the SDK sent it.
    let data: Value = serde_json::from_slice(data).unwrap();
    assert_eq!(data, one_event()["items"][0]["data"]);
    assert_eq!(app.process().await, 1);
}

/// The golden batch `rustybar-browser-minified` through the HTTP route and the worker. The
/// client clock is 120 seconds behind, so each time of the event moves by 120 seconds.
#[laravel::test]
async fn a_browser_batch_gets_the_clock_correction_and_the_full_field_map(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    app.set_time("2026-12-16T10:05:00.300Z");
    let body = fixture("raw/rustybar-browser-minified.json");

    let answer = app
        .send_from(
            post_with(
                &format!("{URI}?key={BROWSER_KEY}&protocol=1.0"),
                &[
                    ("content-type", "text/plain;charset=UTF-8"),
                    ("origin", "https://shop.example.com"),
                ],
                body,
            ),
            Some("198.51.100.7".parse().unwrap()),
        )
        .await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(app.process().await, 1);
    let id = "6e2b9d4a-8c1f-4a7e-b3d5-2f0c9e8a7b61";
    let expected: Value = serde_json::from_slice(&fixture("events/rustybar-browser-minified.json")).unwrap();
    assert_eq!(app.payload(id).await, expected);
    assert_eq!(expected["contexts"]["mothtrap"]["clock_skew_seconds"], 120);
    // The SDK sent 10:02:59.870. The database keeps the corrected time.
    let sql = format!("SELECT CAST(occurred_at AS TEXT) FROM events WHERE CAST(event_id AS TEXT) = '{id}'");
    assert_eq!(app.text(&sql).await.as_deref(), Some("2026-12-16 10:04:59"));
}

// ---- The keys ----

#[laravel::test]
async fn a_browser_key_from_a_browser_page_needs_no_preflight(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let mut body = one_event();
    body["items"][0]["data"]["platform"] = json!("javascript");

    // The simple request of a browser: text/plain, the key and the version in the query.
    let answer = app
        .send(post_with(
            &format!("{URI}?key={BROWSER_KEY}&protocol=1.0"),
            &[
                ("content-type", "text/plain;charset=UTF-8"),
                ("origin", "https://shop.example.com"),
            ],
            serde_json::to_vec(&body).unwrap(),
        ))
        .await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
    assert!(answer.header("access-control-allow-credentials").is_none());
    assert_eq!(app.process().await, 1);
    assert_eq!(app.payload(EVENT_ID).await["platform"], "javascript");

    // The browser key also works in the header.
    let other = batch_of(&[event("44444444-4444-4444-8444-444444444444", "x")]);
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("origin", "https://shop.example.com"),
                ("authorization", &bearer(BROWSER_KEY)),
            ],
            serde_json::to_vec(&other).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
}

#[laravel::test]
async fn each_key_error_has_its_code(laravel: Application) {
    let app = with_keys(&laravel).await;
    let body = serde_json::to_vec(&one_event()).unwrap();
    let cases: Vec<KeyCase<'_>> = vec![
        ("no key", URI.into(), vec![], StatusCode::UNAUTHORIZED, "missing_key"),
        (
            "an empty query key",
            format!("{URI}?key="),
            vec![],
            StatusCode::UNAUTHORIZED,
            "missing_key",
        ),
        (
            "not the key form",
            URI.into(),
            vec![("authorization", bearer("rbs_123"))],
            StatusCode::UNAUTHORIZED,
            "malformed_key",
        ),
        (
            "an uppercase key",
            URI.into(),
            vec![("authorization", bearer(&SERVER_KEY.to_uppercase()))],
            StatusCode::UNAUTHORIZED,
            "malformed_key",
        ),
        (
            "another scheme",
            URI.into(),
            vec![("authorization", format!("Basic {SERVER_KEY}"))],
            StatusCode::UNAUTHORIZED,
            "malformed_key",
        ),
        (
            "a Sentry key",
            URI.into(),
            vec![("authorization", bearer(OLD_SENTRY_KEY))],
            StatusCode::UNAUTHORIZED,
            "malformed_key",
        ),
        (
            "an unknown key",
            URI.into(),
            vec![("authorization", bearer(UNKNOWN_KEY))],
            StatusCode::FORBIDDEN,
            "invalid_key",
        ),
        (
            "two different keys",
            format!("{URI}?key={BROWSER_KEY}"),
            vec![("authorization", bearer(SERVER_KEY))],
            StatusCode::FORBIDDEN,
            "invalid_key",
        ),
        (
            "a disabled key",
            URI.into(),
            vec![("authorization", bearer(DISABLED_SERVER_KEY))],
            StatusCode::FORBIDDEN,
            "key_disabled",
        ),
        (
            "a server key in the query",
            format!("{URI}?key={SERVER_KEY}"),
            vec![],
            StatusCode::FORBIDDEN,
            "key_in_query",
        ),
        (
            "a server key from a browser page",
            URI.into(),
            vec![
                ("authorization", bearer(SERVER_KEY)),
                ("origin", "https://shop.example.com".into()),
            ],
            StatusCode::FORBIDDEN,
            "server_key_in_browser",
        ),
    ];
    for (name, uri, headers, status, code) in cases {
        let mut all = vec![("content-type", "application/json")];
        all.extend(headers.iter().map(|(name, value)| (*name, value.as_str())));
        let answer = app.send(post_with(&uri, &all, body.clone())).await;
        assert_error(&answer, status, code);
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"), "{name}");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

/// The keys of protocol 1.0 (`rbs_` and `rbp_`), the header `Rustybar-Protocol` and an SDK name
/// that starts with `rustybar.` keep working until v1.0.0. A server key of v0.4.0 is stored as a
/// digest with the prefix `rbs_`.
#[laravel::test]
async fn the_names_of_protocol_1_0_keep_working(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let at = "'2026-12-11 09:00:00'";
    let old_server = "rbs_aaaabbbbccccddddeeeeffff00001111";
    let old_browser = "rbp_aaaabbbbccccddddeeeeffff00001111";
    let stored = digest(old_server).unwrap();
    assert!(stored.starts_with("rbs_1111:sha256:"));
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Old server', 'rustybar', '{}', 'server', true, {at}, {at}),
        (1, 'Old browser', 'rustybar', '{old_browser}', 'browser', true, {at}, {at})",
        stored.as_str(),
    ))
    .await;
    app.reload().await;

    let old_batch = |id: &str| {
        json!({
            "sent_at": "2026-12-11T09:59:59.900Z",
            "sdk": {"name": "rustybar.php.laravel", "version": "0.1.0"},
            "items": [event(id, "Card declined")],
        })
    };
    let first = "1a1a1a1a-1a1a-4a1a-8a1a-1a1a1a1a1a1a";
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(old_server)),
                ("rustybar-protocol", "1.0"),
            ],
            serde_json::to_vec(&old_batch(first)).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_protocol(&answer);

    let second = "2b2b2b2b-2b2b-4b2b-8b2b-2b2b2b2b2b2b";
    let answer = app
        .send(post_with(
            &format!("{URI}?key={old_browser}&protocol=1.0"),
            &[
                ("content-type", "text/plain;charset=UTF-8"),
                ("origin", "https://shop.example.com"),
            ],
            serde_json::to_vec(&old_batch(second)).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_protocol(&answer);

    assert_eq!(app.process().await, 2);
    let payload = app.payload(first).await;
    assert_eq!(payload["sdk"]["name"], "rustybar.php.laravel");
    assert_eq!(payload["source"], json!({"protocol": "rustybar", "endpoint": "batch"}));

    // An old server key from a browser page is still a server key.
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(old_server)),
                ("origin", "https://shop.example.com"),
            ],
            serde_json::to_vec(&old_batch("3c3c3c3c-3c3c-4c3c-8c3c-3c3c3c3c3c3c")).unwrap(),
        ))
        .await;
    assert_error(&answer, StatusCode::FORBIDDEN, "server_key_in_browser");
}

/// A key of another kind or scope gets the same answer as an unknown key.
#[laravel::test]
async fn a_key_of_another_kind_or_scope_is_not_valid(laravel: Application) {
    let app = with_keys(&laravel).await;
    // A server key in clear text (the database keeps only digests of server keys), and a Rollbar
    // token with the form of a browser key: neither opens the v1 route.
    let at = "'2026-12-11 09:00:00'";
    let clear_server = "rbs_1234567890abcdef1234567890abcdef";
    let rollbar_browser = "rbp_1234567890abcdef1234567890abcdef";
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Clear', 'rustybar', '{clear_server}', 'server', true, {at}, {at}),
        (1, 'Rollbar', 'rollbar', '{rollbar_browser}', 'post_client_item', true, {at}, {at})"
    ))
    .await;
    app.reload().await;

    for key in [clear_server, rollbar_browser] {
        let answer = app
            .send(post_with(
                URI,
                &[("content-type", "application/json"), ("authorization", &bearer(key))],
                serde_json::to_vec(&one_event()).unwrap(),
            ))
            .await;
        assert_error(&answer, StatusCode::FORBIDDEN, "invalid_key");
    }
}

#[laravel::test]
async fn key_refusals_count_in_the_failure_limit_of_the_address(laravel: Application) {
    let app = with_keys(&laravel).await;
    let scanner = "203.0.113.70";
    let request = |key: &str| {
        post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("x-forwarded-for", scanner),
                ("authorization", &bearer(key)),
            ],
            "{}",
        )
    };

    for attempt in 0..60 {
        let answer = app.send(request(UNKNOWN_KEY)).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "attempt {attempt}");
    }
    // The address is over its limit: a valid key also gets 429, before the key check.
    for key in [UNKNOWN_KEY, SERVER_KEY] {
        let answer = app.send(request(key)).await;
        assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "too_many_failures");
        assert!(answer.header("retry-after").is_some());
    }
    // Another address is not blocked.
    let answer = app.send(server_post(&one_event())).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
}

/// A refusal after the key check does not count in the failure limit.
#[laravel::test]
async fn a_scope_refusal_does_not_count_as_a_failure(laravel: Application) {
    let app = with_keys(&laravel).await;
    let address = "203.0.113.71";
    for _ in 0..61 {
        let answer = app
            .send(post_with(
                &format!("{URI}?key={SERVER_KEY}"),
                &[("content-type", "application/json"), ("x-forwarded-for", address)],
                "{}",
            ))
            .await;
        assert_error(&answer, StatusCode::FORBIDDEN, "key_in_query");
    }
}

// ---- A new key ----

/// Adds an active server key to project 1, as the Keys page does. The key cache does not load it.
async fn make_key(app: &TestApp, key: &str) {
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) \
         VALUES (1, 'New key', 'rustybar', '{}', 'server', true, '2026-12-11 10:00:00', '2026-12-11 10:00:00')",
        digest(key).unwrap().as_str(),
    ))
    .await;
}

/// Sends one event with the key from the address, and returns the status.
async fn send_from(app: &TestApp, key: &str, address: &str) -> StatusCode {
    let headers = [
        ("content-type", "application/json"),
        ("x-forwarded-for", address),
        ("authorization", &bearer(key)),
    ];
    let body = json!({"sdk": {"name": "test", "version": "1"}, "items": [event(&new_id(), "refund")]});
    app.send(post_with(URI, &headers, body.to_string())).await.status
}

fn nth_key(number: usize) -> String {
    format!("mts_{number:032x}")
}

fn next_second(app: &TestApp) {
    app.clock.set(app.state.now() + chrono::Duration::seconds(1));
}

#[laravel::test]
async fn a_new_key_works_at_once(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        make_key(&app, &nth_key(1)).await;
        assert_eq!(send_from(&app, &nth_key(1), "203.0.113.80").await, StatusCode::ACCEPTED);
        // The cache has the project of the key too, so the worker stores the event.
        assert_eq!(app.process().await, 1);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);

        let browser = "mtp_00000000000000000000000000000001";
        app.exec(&format!(
            "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) \
             VALUES (1, 'New page', 'rustybar', '{browser}', 'browser', true, '2026-12-11 10:00:00', '2026-12-11 10:00:00')"
        ))
        .await;
        assert_eq!(send_from(&app, browser, "203.0.113.80").await, StatusCode::ACCEPTED);
    }
}

/// Many processes of an app start with the new key at the same time.
#[laravel::test]
async fn each_first_request_of_a_new_key_works(laravel: Application) {
    let app = with_keys(&laravel).await;
    make_key(&app, &nth_key(1)).await;

    let key = nth_key(1);
    let answers = futures_util::future::join_all((0..30).map(|_| send_from(&app, &key, "203.0.113.80"))).await;

    assert_eq!(answers, [StatusCode::ACCEPTED; 30]);
}

/// The ingest remembers a wrong key for the rest of the second only.
#[laravel::test]
async fn a_wrong_key_works_one_second_after_it_exists(laravel: Application) {
    let app = with_keys(&laravel).await;
    let key = nth_key(1);
    assert_eq!(send_from(&app, &key, "203.0.113.80").await, StatusCode::FORBIDDEN);
    make_key(&app, &key).await;
    assert_eq!(
        send_from(&app, &key, "203.0.113.81").await,
        StatusCode::FORBIDDEN,
        "no second read in the same second"
    );

    next_second(&app);
    assert_eq!(send_from(&app, &key, "203.0.113.80").await, StatusCode::ACCEPTED);
}

#[laravel::test]
async fn wrong_keys_have_a_limit_for_each_address(laravel: Application) {
    let app = with_keys(&laravel).await;
    make_key(&app, &nth_key(1)).await;

    // One address uses its reads of the second. The other addresses keep theirs.
    for number in 100..105 {
        send_from(&app, &nth_key(number), "203.0.113.80").await;
    }
    assert_eq!(
        send_from(&app, &nth_key(1), "203.0.113.80").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(send_from(&app, &nth_key(1), "203.0.113.81").await, StatusCode::ACCEPTED);
}

#[laravel::test]
async fn wrong_keys_have_a_limit_in_total(laravel: Application) {
    let app = with_keys(&laravel).await;
    make_key(&app, &nth_key(1)).await;

    for number in 100..120 {
        send_from(&app, &nth_key(number), &format!("198.51.100.{number}")).await;
    }
    assert_eq!(
        send_from(&app, &nth_key(1), "203.0.113.80").await,
        StatusCode::FORBIDDEN
    );
    // A key that the cache has needs no read.
    assert_eq!(send_from(&app, SERVER_KEY, "203.0.113.80").await, StatusCode::ACCEPTED);

    next_second(&app);
    assert_eq!(send_from(&app, &nth_key(1), "203.0.113.80").await, StatusCode::ACCEPTED);
}

/// The read of a new key loads the cache. A key that a person turns off in the same second after
/// that load has the same stamp, and the next check must see it.
#[laravel::test]
async fn a_key_that_is_turned_off_stops_at_the_next_check(laravel: Application) {
    let app = with_keys(&laravel).await;
    make_key(&app, &nth_key(1)).await;
    app.state.keys().refresh().await.unwrap();
    // A rotate in the same second: the stamp of the tables stays.
    let rotated = digest(&nth_key(2)).unwrap();
    app.exec(&format!(
        "UPDATE project_keys SET public_key = '{}' WHERE name = 'New key'",
        rotated.as_str()
    ))
    .await;
    assert_eq!(send_from(&app, &nth_key(2), "203.0.113.80").await, StatusCode::ACCEPTED);

    app.exec("UPDATE project_keys SET is_active = false WHERE name = 'New key'")
        .await;
    app.state.keys().refresh().await.unwrap();
    assert_eq!(
        send_from(&app, &nth_key(2), "203.0.113.80").await,
        StatusCode::FORBIDDEN
    );
}

/// The read of a new key, a check of the cache and then a change, all in one second.
#[laravel::test]
async fn a_change_after_a_new_key_and_a_check_in_one_second_is_seen(laravel: Application) {
    let app = with_keys(&laravel).await;
    make_key(&app, &nth_key(1)).await;
    assert_eq!(send_from(&app, &nth_key(1), "203.0.113.80").await, StatusCode::ACCEPTED);
    app.state.keys().refresh().await.unwrap();

    app.exec("UPDATE project_keys SET is_active = false WHERE name = 'New key'")
        .await;
    app.state.keys().refresh().await.unwrap();
    assert_eq!(
        send_from(&app, &nth_key(1), "203.0.113.80").await,
        StatusCode::FORBIDDEN
    );
}

// ---- The body and the batch shape ----

#[laravel::test]
async fn each_body_error_has_its_code(laravel: Application) {
    let app = with_keys(&laravel).await;
    let auth = bearer(SERVER_KEY);
    let headers = |content_type: &'static str| vec![("content-type", content_type), ("authorization", auth.as_str())];
    let coded = |coding: &'static str| {
        vec![
            ("content-type", "application/json"),
            ("content-encoding", coding),
            ("authorization", auth.as_str()),
        ]
    };
    let items = |count: usize| {
        let items: Vec<Value> = (0..count).map(|_| json!({"type": "event", "data": {}})).collect();
        serde_json::to_vec(&json!({ "items": items })).unwrap()
    };
    let cases: Vec<BodyCase<'_>> = vec![
        (
            "not JSON",
            headers("application/json"),
            b"not json".to_vec(),
            StatusCode::BAD_REQUEST,
            "invalid_json",
        ),
        (
            "a list",
            headers("application/json"),
            b"[]".to_vec(),
            StatusCode::BAD_REQUEST,
            "invalid_batch",
        ),
        (
            "no items",
            headers("application/json"),
            b"{}".to_vec(),
            StatusCode::BAD_REQUEST,
            "invalid_batch",
        ),
        (
            "an empty list",
            headers("application/json"),
            items(0),
            StatusCode::BAD_REQUEST,
            "invalid_batch",
        ),
        (
            "an item with no data",
            headers("application/json"),
            br#"{"items": [{"type": "event"}]}"#.to_vec(),
            StatusCode::BAD_REQUEST,
            "invalid_batch",
        ),
        (
            "101 items",
            headers("application/json"),
            items(101),
            StatusCode::BAD_REQUEST,
            "too_many_items",
        ),
        (
            "a form",
            headers("application/x-www-form-urlencoded"),
            items(1),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
        (
            "an unknown coding",
            coded("compress"),
            items(1),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_encoding",
        ),
        (
            "three codings",
            coded("gzip, gzip, gzip"),
            items(1),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_encoding",
        ),
        (
            "a body that is not gzip",
            coded("gzip"),
            items(1),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_encoding",
        ),
    ];
    for (name, headers, body, status, code) in cases {
        let answer = app.send(post_with(URI, &headers, body)).await;
        assert_eq!(answer.status, status, "{name}");
        assert_error(&answer, status, code);
    }
    assert_eq!(app.state.spool().pending(), 0);
}

#[laravel::test]
async fn a_body_over_20_mib_is_413(laravel: Application) {
    let app = with_keys(&laravel).await;
    let auth = bearer(SERVER_KEY);
    let large = vec![b' '; 20 * 1024 * 1024 + 1];
    let answer = app
        .send(post_with(
            URI,
            &[("content-type", "application/json"), ("authorization", &auth)],
            large,
        ))
        .await;
    assert_error(&answer, StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");

    // After the decompression, the same limit applies.
    let bomb = gzip(&vec![b' '; 21 * 1024 * 1024]);
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("content-encoding", "gzip"),
                ("authorization", &auth),
            ],
            bomb,
        ))
        .await;
    assert_error(&answer, StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
}

#[laravel::test]
async fn item_errors_reject_only_their_item(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let large = "x".repeat(1024 * 1024);
    let body = json!({
        "sdk": {"name": "rustybar.php", "version": "1.0.0"},
        "items": [
            event(EVENT_ID, "Card declined"),
            {"type": "check_in", "id": "7a8b9c0d-1e2f-4a3b-8c4d-5e6f7a8b9c0d", "data": {"monitor": "import"}},
            {"type": "event", "id": "42", "data": {}},
            {"type": "event", "id": "55555555-5555-4555-8555-555555555555", "data": "text"},
            {"type": "event", "id": "66666666-6666-4666-8666-666666666666", "data": {"extra": {"blob": large}}},
        ],
    });

    let answer = app.send(server_post(&body)).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 1);
    assert_eq!(answer.json["rejected"], 4);
    let items = answer.json["items"].as_array().unwrap();
    assert_eq!(items[0], json!({"id": EVENT_ID, "status": "accepted"}));
    let rejected: Vec<(Value, Value, Value)> = items[1..]
        .iter()
        .map(|item| {
            assert_eq!(item["status"], "rejected");
            (
                item["id"].clone(),
                item["error"]["code"].clone(),
                item["error"]["path"].clone(),
            )
        })
        .collect();
    assert_eq!(
        rejected,
        vec![
            (
                json!("7a8b9c0d-1e2f-4a3b-8c4d-5e6f7a8b9c0d"),
                json!("unsupported_item_type"),
                json!("/items/1/type")
            ),
            (json!("42"), json!("invalid_item"), json!("/items/2/id")),
            (
                json!("55555555-5555-4555-8555-555555555555"),
                json!("invalid_item"),
                json!("/items/3/data")
            ),
            (
                json!("66666666-6666-4666-8666-666666666666"),
                json!("item_too_large"),
                json!("/items/4/data")
            ),
        ]
    );
    assert_eq!(app.process().await, 1);
}

/// The worker cannot read these events. Before, the answer was `accepted`, and then the worker
/// dropped them.
#[laravel::test]
async fn an_event_that_the_worker_cannot_read_is_rejected(laravel: Application) {
    let app = with_keys(&laravel).await;
    let deep = |levels: usize| format!(r#"{{"extra":{}1{}}}"#, "[".repeat(levels), "]".repeat(levels));
    for (data, status) in [
        (deep(200), "rejected"),
        (r#"{"extra":{"n":1e999}}"#.to_owned(), "rejected"),
        (
            r#"{"extra":{"a":{"b":1,"$serde_json::private::RawValue":"x"}}}"#.to_owned(),
            "rejected",
        ),
        (deep(100), "accepted"),
        (
            r#"{"message":"a \u00e9","extra":{"n":-1.5e10,"b":[true,null]}}"#.to_owned(),
            "accepted",
        ),
    ] {
        let body =
            format!(r#"{{"items":[{{"type":"event","data":{data}}},{{"type":"event","data":{{"message":"x"}}}}]}}"#);
        let authorization = format!("Bearer {SERVER_KEY}");
        let answer = app
            .send(post_with(
                BATCH_URI,
                &[("content-type", "application/json"), ("authorization", &authorization)],
                body.into_bytes(),
            ))
            .await;
        let item = &answer.json["items"][0];
        assert_eq!(item["status"], status, "{}", answer.text);
        if status == "rejected" {
            assert_eq!(item["error"]["code"], "invalid_item");
            assert_eq!(item["error"]["path"], "/items/0/data");
        }
    }
    // The answer is true: the worker writes each accepted event.
    let mut app = app;
    app.process().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 7);
}

#[laravel::test]
async fn a_batch_with_no_accepted_item_is_422(laravel: Application) {
    let app = with_keys(&laravel).await;
    let body = json!({"items": [{"type": "check_in", "id": EVENT_ID, "data": {}}]});

    let answer = app.send(server_post(&body)).await;

    assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "no_item_accepted");
    assert_eq!(answer.json["protocol"], "1.4");
    assert_eq!(answer.json["accepted"], 0);
    assert_eq!(answer.json["rejected"], 1);
    assert_eq!(answer.json["items"][0]["error"]["code"], "unsupported_item_type");
    assert_eq!(app.state.spool().pending(), 0);
}

// ---- The routes ----

#[laravel::test]
async fn an_unknown_version_and_another_method_have_their_codes(laravel: Application) {
    let app = with_keys(&laravel).await;
    for uri in ["/api/ingest/v2/batch", "/api/ingest/v2/batch/", "/api/ingest/v0/batch"] {
        let answer = app
            .send(post_with(
                uri,
                &[
                    ("content-type", "application/json"),
                    ("authorization", &bearer(SERVER_KEY)),
                ],
                serde_json::to_vec(&one_event()).unwrap(),
            ))
            .await;
        assert_error(&answer, StatusCode::NOT_FOUND, "unknown_version");
    }
    for method in ["GET", "PUT", "DELETE"] {
        let answer = app
            .send(Request::builder().method(method).uri(URI).body(Body::empty()).unwrap())
            .await;
        assert_error(&answer, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

// ---- CORS ----

#[laravel::test]
async fn the_preflight_has_the_v1_header_lists(laravel: Application) {
    let app = with_keys(&laravel).await;
    for uri in [URI, "/api/ingest/v1/batch/"] {
        let answer = app
            .send(
                Request::options(uri)
                    .header("origin", "https://shop.example.com")
                    .header("access-control-request-method", "POST")
                    .header("access-control-request-headers", "authorization, content-type")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(answer.status, StatusCode::NO_CONTENT, "{uri}");
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
        assert_eq!(answer.header("access-control-allow-methods"), Some("POST, OPTIONS"));
        assert_eq!(
            answer.header("access-control-allow-headers"),
            Some("authorization, content-type, content-encoding, mothtrap-protocol, rustybar-protocol")
        );
        assert_eq!(answer.header("access-control-max-age"), Some("3600"));
        assert!(answer.header("access-control-allow-credentials").is_none());
    }

    let answer = app.send(server_post(&one_event())).await;
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
    assert_eq!(
        answer.header("access-control-expose-headers"),
        Some(
            "retry-after, ratelimit-limit, ratelimit-remaining, ratelimit-reset, mothtrap-rate-limits, mothtrap-protocol, rustybar-rate-limits, rustybar-protocol, deprecation, sunset"
        )
    );
    assert!(answer.header("access-control-allow-credentials").is_none());
}

// ---- The allowed origins of a browser key ----

/// Sets the allowed origins of the browser key (a JSON text, or `NULL`) and loads the key cache.
async fn limit_origins(app: &TestApp, origins: &str) {
    app.exec(&format!(
        "UPDATE project_keys SET allowed_origins = {origins}, updated_at = '2026-12-11 09:30:00' \
         WHERE public_key = '{BROWSER_KEY}'"
    ))
    .await;
    app.reload().await;
}

/// A simple browser request with the browser key in the query, from the origin (or with no
/// `Origin` header).
fn browser_from(origin: Option<&str>, id: &str) -> Request<Body> {
    let mut headers = vec![("content-type", "text/plain;charset=UTF-8")];
    if let Some(origin) = origin {
        headers.push(("origin", origin));
    }
    post_with(
        &format!("{URI}?key={BROWSER_KEY}&protocol=1.1"),
        &headers,
        serde_json::to_vec(&batch_of(&[event(id, "Card declined")])).unwrap(),
    )
}

fn preflight(uri: &str, origin: &str) -> Request<Body> {
    Request::options(uri)
        .header("origin", origin)
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-encoding")
        .body(Body::empty())
        .unwrap()
}

#[laravel::test]
async fn a_browser_key_with_an_empty_list_accepts_each_origin(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    limit_origins(&app, "'[]'").await;

    let answer = app.send(browser_from(Some("https://any.example"), EVENT_ID)).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
    assert!(answer.header("vary").is_none());
    let answer = app
        .send(browser_from(None, "11111111-1111-4111-8111-111111111111"))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(app.process().await, 2);
}

#[laravel::test]
async fn a_browser_key_with_allowed_origins_accepts_only_these_origins(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    limit_origins(
        &app,
        r#"'["https://shop.example.com", "https://*.example.org", "http://localhost:5173"]'"#,
    )
    .await;

    let allowed = [
        ("https://shop.example.com", "11111111-1111-4111-8111-111111111111"),
        ("https://shop.example.com:443", "22222222-2222-4222-8222-222222222222"),
        ("https://eu.example.org", "33333333-3333-4333-8333-333333333333"),
        ("http://localhost:5173", "44444444-4444-4444-8444-444444444444"),
    ];
    for (origin, id) in allowed {
        let answer = app.send(browser_from(Some(origin), id)).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED, "{origin}: {}", answer.text);
        assert_eq!(answer.header("access-control-allow-origin"), Some(origin), "{origin}");
        assert_eq!(answer.header("vary"), Some("Origin"), "{origin}");
        assert!(answer.header("access-control-expose-headers").is_some(), "{origin}");
    }

    let refused = [
        Some("https://other.example.com"),
        Some("https://shop.example.com:8443"),
        Some("http://shop.example.com"),
        Some("https://example.org"),
        Some("https://a.b.example.org"),
        Some("http://localhost:3000"),
        Some("null"),
        None,
    ];
    for origin in refused {
        let answer = app
            .send(browser_from(origin, "55555555-5555-4555-8555-555555555555"))
            .await;
        assert_error(&answer, StatusCode::FORBIDDEN, "origin_not_allowed");
        // The refusal keeps "*", so that a browser SDK can read the code.
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"), "{origin:?}");
    }

    // The browser key in the header gets the same check.
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("origin", "https://other.example.com"),
                ("authorization", &bearer(BROWSER_KEY)),
            ],
            serde_json::to_vec(&one_event()).unwrap(),
        ))
        .await;
    assert_error(&answer, StatusCode::FORBIDDEN, "origin_not_allowed");

    // Only the allowed origins wrote events.
    assert_eq!(app.process().await, 4);

    // The server key has no list, so its check does not change.
    let answer = app.send(server_post(&one_event())).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
}

#[laravel::test]
async fn a_refused_origin_does_not_count_as_a_failure(laravel: Application) {
    let app = with_keys(&laravel).await;
    limit_origins(&app, r#"'["https://shop.example.com"]'"#).await;
    let address = "203.0.113.72";
    for _ in 0..61 {
        let answer = app
            .send(post_with(
                &format!("{URI}?key={BROWSER_KEY}"),
                &[
                    ("content-type", "text/plain"),
                    ("origin", "https://other.example.com"),
                    ("x-forwarded-for", address),
                ],
                "{}",
            ))
            .await;
        assert_error(&answer, StatusCode::FORBIDDEN, "origin_not_allowed");
    }
}

#[laravel::test]
async fn the_preflight_echoes_only_an_allowed_origin(laravel: Application) {
    let app = with_keys(&laravel).await;
    limit_origins(&app, r#"'["https://shop.example.com"]'"#).await;
    let with_key = format!("{URI}?key={BROWSER_KEY}&protocol=1.1");

    let answer = app.send(preflight(&with_key, "https://shop.example.com")).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.text);
    assert_eq!(
        answer.header("access-control-allow-origin"),
        Some("https://shop.example.com")
    );
    assert_eq!(answer.header("vary"), Some("Origin"));
    assert_eq!(answer.header("access-control-allow-methods"), Some("POST, OPTIONS"));
    assert_eq!(
        answer.header("access-control-allow-headers"),
        Some("authorization, content-type, content-encoding, mothtrap-protocol, rustybar-protocol")
    );
    assert_eq!(answer.header("access-control-max-age"), Some("3600"));

    let answer = app.send(preflight(&with_key, "https://other.example.com")).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
    assert_eq!(answer.json["error"]["code"], "origin_not_allowed");
    assert!(answer.header("access-control-allow-origin").is_none());

    // With no key in the query, the server cannot know the key. The POST gets the check.
    let answer = app.send(preflight(URI, "https://other.example.com")).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));

    // A browser key with no list, or an unknown key, keeps "*".
    limit_origins(&app, "NULL").await;
    for uri in [with_key.clone(), format!("{URI}?key={UNKNOWN_KEY}")] {
        let answer = app.send(preflight(&uri, "https://other.example.com")).await;
        assert_eq!(answer.status, StatusCode::NO_CONTENT, "{uri}");
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"), "{uri}");
    }
}

// ---- The limits ----

/// Sets the rate limit of the active server key.
async fn limit_server_key(app: &TestApp, limit: i64) {
    app.exec(&format!(
        "UPDATE project_keys SET rate_limit_per_minute = {limit}, updated_at = '2026-12-11 09:30:00' WHERE kind = 'rustybar' AND scope = 'server' AND is_active = true"
    ))
    .await;
    app.reload().await;
}

/// The `RateLimit-*` headers of an answer: the limit, the remaining tokens and the reset.
fn quota(answer: &Answer) -> (Option<&str>, Option<&str>, Option<&str>) {
    (
        answer.header("ratelimit-limit"),
        answer.header("ratelimit-remaining"),
        answer.header("ratelimit-reset"),
    )
}

const IDS: [&str; 4] = [
    "11111111-1111-4111-8111-111111111111",
    "22222222-2222-4222-8222-222222222222",
    "33333333-3333-4333-8333-333333333333",
    "44444444-4444-4444-8444-444444444444",
];

#[laravel::test]
async fn a_batch_with_more_events_than_tokens_accepts_the_first_events(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    limit_server_key(&app, 2).await;
    let body = batch_of(&[
        event(IDS[0], "x"),
        json!({"type": "check_in", "id": IDS[1], "data": {}}),
        event(IDS[2], "x"),
        event(IDS[3], "x"),
    ]);

    let answer = app.send(server_post(&body)).await;

    // The bucket has 2 tokens: the first 2 events are accepted, the third event is refused.
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 2);
    assert_eq!(answer.json["rejected"], 2);
    let items = answer.json["items"].as_array().unwrap();
    assert_eq!(items[0], json!({"id": IDS[0], "status": "accepted"}));
    assert_eq!(items[1]["error"]["code"], "unsupported_item_type");
    assert_eq!(items[2], json!({"id": IDS[2], "status": "accepted"}));
    assert_eq!(items[3]["id"], IDS[3]);
    assert_eq!(items[3]["status"], "rejected");
    assert_eq!(items[3]["error"]["code"], "rate_limited");
    assert_eq!(items[3]["error"]["path"], "/items/3");
    // The bucket is empty. It gets one token each 30 seconds.
    assert_eq!(quota(&answer), (Some("2"), Some("0"), Some("30")));
    assert_protocol(&answer);
    assert_eq!(rate_limits(&answer), Some("86400:check_in:server:unsupported"));
    assert!(answer.header("retry-after").is_none());
    assert_eq!(app.process().await, 2);
    assert_eq!(
        app.count(&format!(
            "SELECT COUNT(*) FROM events WHERE CAST(event_id AS TEXT) = '{}'",
            IDS[3]
        ))
        .await,
        0
    );

    // No token: the answer comes before the read of the body.
    let answer = app.send(server_post(&one_event())).await;
    assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert_eq!(answer.header("retry-after"), Some("30"));
    assert_eq!(rate_limits(&answer), Some("30::key:rate_limited"));
    assert_eq!(quota(&answer), (Some("2"), Some("0"), Some("30")));

    // 30 seconds later, one event fits.
    app.set_time("2026-12-11T10:00:30Z");
    let answer = app.send(server_post(&batch_of(&[event(IDS[3], "x")]))).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 1);
    assert!(rate_limits(&answer).is_none());
}

#[laravel::test]
async fn the_project_limit_is_the_tightest_bucket(laravel: Application) {
    let app = with_keys(&laravel).await;
    limit_server_key(&app, 10).await;
    app.exec("UPDATE projects SET rate_limit_per_minute = 3, updated_at = '2026-12-11 09:30:00' WHERE id = 1")
        .await;
    app.reload().await;

    let answer = app.send(server_post(&batch_of(&IDS.map(|id| event(id, "x"))))).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 3);
    assert_eq!(quota(&answer), (Some("3"), Some("0"), Some("20")));

    let answer = app.send(server_post(&one_event())).await;
    assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert_eq!(rate_limits(&answer), Some("20::project:rate_limited"));
}

#[laravel::test]
async fn each_answer_after_the_key_check_has_the_rate_limit_headers(laravel: Application) {
    let app = with_keys(&laravel).await;

    // 202: the default limit of the project, less one event.
    let answer = app.send(server_post(&one_event())).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(quota(&answer), (Some("1000"), Some("999"), Some("0")));
    assert!(rate_limits(&answer).is_none());

    // 422: no token is taken. The unsupported types are in `Rustybar-Rate-Limits`.
    let body = json!({"items": [
        {"type": "check_in", "id": IDS[0], "data": {}},
        {"type": "feedback", "id": IDS[1], "data": {}},
        {"type": "check_in", "id": IDS[2], "data": {}},
        {"type": "Not A Type!", "id": IDS[3], "data": {}},
    ]});
    let answer = app.send(server_post(&body)).await;
    assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "no_item_accepted");
    assert_eq!(quota(&answer), (Some("1000"), Some("999"), Some("0")));
    assert_eq!(rate_limits(&answer), Some("86400:check_in;feedback:server:unsupported"));

    // 400 and 415 after the key check also have the headers.
    let answer = app
        .send(post_with(
            URI,
            &[("content-type", "image/png"), ("authorization", &bearer(SERVER_KEY))],
            "x",
        ))
        .await;
    assert_error(&answer, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type");
    assert_eq!(quota(&answer), (Some("1000"), Some("999"), Some("0")));

    // A refusal of the key has no bucket.
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(UNKNOWN_KEY)),
            ],
            "{}",
        ))
        .await;
    assert_error(&answer, StatusCode::FORBIDDEN, "invalid_key");
    assert_eq!(quota(&answer), (None, None, None));
}

#[laravel::test]
async fn a_server_with_no_limit_sends_no_rate_limit_headers(laravel: Application) {
    let app = with_keys(&laravel)
        .await
        .with_settings(|s| s.default_rate_limit = None)
        .await;
    app.reload().await;

    let answer = app.send(server_post(&one_event())).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(quota(&answer), (None, None, None));
}

#[laravel::test]
async fn a_too_many_failures_answer_has_the_bucket_of_the_address(laravel: Application) {
    let app = with_keys(&laravel).await;
    let request = || {
        post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("x-forwarded-for", "203.0.113.72"),
                ("authorization", &bearer(UNKNOWN_KEY)),
            ],
            "{}",
        )
    };
    for _ in 0..60 {
        app.send(request()).await;
    }

    let answer = app.send(request()).await;

    assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "too_many_failures");
    assert_eq!(answer.header("retry-after"), Some("1"));
    assert_eq!(rate_limits(&answer), Some("1::key"));
    assert_eq!(quota(&answer), (Some("60"), Some("0"), Some("1")));
}

/// A browser request from a client address.
fn browser_post(address: &str, body: &Value) -> Request<Body> {
    post_with(
        &format!("{URI}?key={BROWSER_KEY}"),
        &[
            ("content-type", "text/plain"),
            ("origin", "https://shop.example.com"),
            ("x-forwarded-for", address),
        ],
        serde_json::to_vec(body).unwrap(),
    )
}

/// A crawler renders each page with the same random numbers, so its SDK makes the same ids on each page.
/// The server keeps each error, and a retry is still a duplicate.
#[laravel::test]
async fn two_errors_of_a_crawler_with_one_id_are_two_events(laravel: Application) {
    const GOOGLEBOT: &str = "Mozilla/5.0 (Linux; Android 6.0.1; Nexus 5X Build/MMB29P) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)";
    const CHROME: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36";
    let mut app = with_keys(&laravel).await;
    let pages = [
        event(IDS[0], "the cart is empty"),
        event(IDS[0], "the price is missing"),
    ];

    for (user_agent, stored) in [(GOOGLEBOT, 2), (CHROME, 3)] {
        // Each page sends its error, and then each one sends it again.
        for page in pages.iter().chain(&pages) {
            let mut request = browser_post("203.0.113.9", &batch_of(std::slice::from_ref(page)));
            request.headers_mut().insert("user-agent", user_agent.parse().unwrap());
            let answer = app.send(request).await;
            assert_eq!(answer.json["accepted"], 1, "{}", answer.text);
            assert_eq!(app.process().await, 1);
        }
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, stored, "{user_agent}");
        assert_eq!(app.count("SELECT SUM(times_seen) FROM issues").await, stored);
    }
    // The id of a person stays: the app can show it.
    app.payload(IDS[0]).await;
}

/// The server fills the user agent of the visitor. It fills the address only when the SDK asks for it
/// with `infer_ip`, because an SDK with no permission for the address sends no flag.
#[laravel::test]
async fn a_browser_event_gets_the_user_agent_of_the_call_and_no_address(laravel: Application) {
    const FIREFOX: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:146.0) Gecko/20100101 Firefox/146.0";
    let mut app = with_keys(&laravel).await;
    let mut events = IDS.map(|id| event(id, "x"));
    events[1]["data"]["request"] = json!({ "headers": { "user-agent": "curl/8.5.0" } });
    events[2]["data"]["user"] = json!({ "id": "7" });
    events[3]["data"]["user"] = json!({ "infer_ip": true });
    let mut request = browser_post("203.0.113.9", &batch_of(&events));
    request.headers_mut().insert("user-agent", FIREFOX.parse().unwrap());

    let answer = app.send(request).await;
    assert_eq!(answer.json["accepted"], 4, "{}", answer.text);
    assert_eq!(app.process().await, 4);

    let bare = app.payload(IDS[0]).await;
    assert_eq!(bare["request"], json!({ "headers": { "User-Agent": FIREFOX } }));
    assert!(bare.get("user").is_none());
    let sent = app.payload(IDS[1]).await;
    assert_eq!(sent["request"], json!({ "headers": { "user-agent": "curl/8.5.0" } }));
    assert_eq!(app.payload(IDS[2]).await["user"], json!({ "id": "7" }));
    assert_eq!(
        app.payload(IDS[3]).await["user"],
        json!({ "ip_address": "203.0.113.9" })
    );

    // The user agent is not a part of the grouping.
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
}

#[laravel::test]
async fn a_pii_rule_filters_the_user_agent_of_the_call(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    app.exec("UPDATE projects SET scrub_rules = '[{\"type\":\"key\",\"value\":\"user-agent\"}]', updated_at = '2026-12-11 09:30:00' WHERE id = 1")
        .await;
    app.reload().await;
    let mut request = browser_post("203.0.113.9", &batch_of(&[event(IDS[0], "x")]));
    request
        .headers_mut()
        .insert("user-agent", "curl/8.5.0".parse().unwrap());
    let answer = app.send(request).await;
    assert_eq!(answer.json["accepted"], 1, "{}", answer.text);
    assert_eq!(app.process().await, 1);

    let headers = app.payload(IDS[0]).await["request"]["headers"].clone();
    assert_eq!(headers, json!({ "User-Agent": "[Filtered]" }));
}

#[laravel::test]
async fn a_browser_key_has_a_limit_for_each_client_address(laravel: Application) {
    let app = with_keys(&laravel)
        .await
        .with_settings(|s| s.browser_rate_limit = Some(3))
        .await;
    app.reload().await;
    let four = batch_of(&IDS.map(|id| event(id, "x")));

    for address in ["203.0.113.9", "2001:db8:5:6::1"] {
        let answer = app.send(browser_post(address, &four)).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED, "{address}: {}", answer.text);
        assert_eq!(answer.json["accepted"], 3, "{address}");
        assert_eq!(answer.json["items"][3]["error"]["code"], "rate_limited");
        assert_eq!(quota(&answer), (Some("3"), Some("0"), Some("20")), "{address}");
    }

    // The same address, and another address of the same IPv6 /64, have no token.
    for address in ["203.0.113.9", "2001:db8:5:6:ffff::2"] {
        let answer = app.send(browser_post(address, &one_event())).await;
        assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        assert_eq!(rate_limits(&answer), Some("20::key:rate_limited"));
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
    }

    // Another address and another /64 have their own buckets.
    for address in ["203.0.113.10", "2001:db8:5:7::1"] {
        let answer = app.send(browser_post(address, &one_event())).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED, "{address}: {}", answer.text);
    }

    // A server key from the same address has no address limit.
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &bearer(SERVER_KEY)),
                ("x-forwarded-for", "203.0.113.9"),
            ],
            serde_json::to_vec(&four).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["accepted"], 4);
}

#[laravel::test]
async fn the_ingest_writes_a_server_key_from_a_browser_to_the_cache(laravel: Application) {
    let app = with_keys(&laravel).await;
    let key_id = app.count("SELECT id FROM project_keys WHERE name = 'Server key'").await;
    let from_browser = || {
        post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("origin", "https://shop.example.com"),
                ("authorization", &bearer(SERVER_KEY)),
            ],
            serde_json::to_vec(&one_event()).unwrap(),
        )
    };
    let cached = || async move {
        laravel::cache::get::<BrowserUse>(&server_key_in_browser::cache_key(key_id))
            .await
            .unwrap()
    };

    let answer = app.send(from_browser()).await;
    assert_error(&answer, StatusCode::FORBIDDEN, "server_key_in_browser");
    // The memory has the refusal. The cache gets it on the next run of the keys tick.
    assert_eq!(cached().await, None);
    app.ingest.refresh_keys().await;
    let first = time(T0).timestamp();
    assert_eq!(
        cached().await,
        Some(BrowserUse {
            key: digest(SERVER_KEY).unwrap().as_str().to_owned(),
            at: first,
        })
    );

    // A refusal 10 seconds later waits until the last write is one minute old.
    app.set_time("2026-12-11T10:00:10Z");
    app.send(from_browser()).await;
    app.ingest.refresh_keys().await;
    assert_eq!(cached().await.unwrap().at, first);
    app.set_time("2026-12-11T10:01:00Z");
    app.ingest.refresh_keys().await;
    assert_eq!(cached().await.unwrap().at, first + 10);
}

#[laravel::test]
async fn a_full_spool_answers_429_spool_full(laravel: Application) {
    let app = with_keys(&laravel)
        .await
        .with_settings(|s| s.spool_max_bytes = 100)
        .await;
    app.reload().await;
    assert_eq!(app.send(server_post(&one_event())).await.status, StatusCode::ACCEPTED);

    let answer = app.send(server_post(&one_event())).await;
    assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "spool_full");
    assert_eq!(answer.header("retry-after"), Some("10"));
    // The whole spool is full: the scope is the server.
    assert_eq!(rate_limits(&answer), Some("10::server:spool_full"));
    assert_eq!(quota(&answer), (Some("1000"), Some("999"), Some("0")));
}

#[laravel::test]
async fn a_busy_decoder_answers_429_busy(laravel: Application) {
    let app = with_keys(&laravel)
        .await
        .with_settings(|s| {
            s.decode_slots = 0;
            s.decode_wait = Duration::from_millis(50);
        })
        .await;
    app.reload().await;

    let answer = app.send(server_post(&one_event())).await;
    assert_error(&answer, StatusCode::TOO_MANY_REQUESTS, "busy");
    assert_eq!(answer.header("retry-after"), Some("1"));
    assert_eq!(rate_limits(&answer), Some("1::server"));
}

#[laravel::test]
async fn a_slow_body_gets_408_body_timeout(laravel: Application) {
    let app = with_keys(&laravel)
        .await
        .with_settings(|s| s.body_timeout = Duration::from_millis(200))
        .await;
    app.reload().await;
    let chunks = futures_util::stream::iter([Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"{"))]);
    let body = Body::from_stream(futures_util::StreamExt::chain(chunks, futures_util::stream::pending()));
    let request = post_with(
        URI,
        &[
            ("content-type", "application/json"),
            ("authorization", &bearer(SERVER_KEY)),
        ],
        body,
    );

    let call = app::ingest::http::batch::batch(&app.state, request, Some("198.51.100.4".into()));
    let response = tokio::time::timeout(Duration::from_secs(5), call).await.unwrap();

    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
}
