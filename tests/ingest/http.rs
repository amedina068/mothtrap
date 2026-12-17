//! The HTTP layer: the health route, the auth of each route, the
//! encodings, the content types, CORS, the limits and the rate limits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ingest_support::*;
use axum::body::Body;
use axum::http::Request;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn store_uri() -> String {
    format!("/api/1/store/?sentry_key={SENTRY_KEY}")
}

fn small_event() -> Value {
    json!({"message": "Hello", "platform": "python"})
}

async fn health(app: &TestApp) -> Value {
    app.send(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .json
}

#[laravel::test]
async fn healthz_reports_the_database_and_the_ingest(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    send_event(&app, &small_event()).await;

    let answer = app.send(Request::get("/healthz").body(Body::empty()).unwrap()).await;

    assert_eq!(answer.status, StatusCode::OK);
    let json = answer.json;
    assert_eq!(json["status"], "ok");
    let driver = match app.backend {
        Backend::Sqlite => "sqlite",
        Backend::Postgres => "pgsql",
    };
    assert_eq!(json["database"]["driver"], driver);
    assert_eq!(json["database"]["status"], "ok");
    assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    let ingest = &json["ingest"];
    assert!(ingest["spool"]["bytes"].as_u64().unwrap() > 0);
    assert_eq!(ingest["spool"]["max_bytes"], 512 * 1024 * 1024);
    assert_eq!(ingest["spool"]["pending_events"], 1);
    assert_eq!(ingest["spool"]["full"], false);
    assert_eq!(ingest["last_minute"]["accepted"], 1);
    assert_eq!(ingest["last_minute"]["rate_limited"], 0);
    assert_eq!(ingest["totals"]["accepted"], 1);
    assert!(ingest["worker"]["lag_seconds"].is_number());
}

#[laravel::test]
async fn ingest_healthz_is_the_same_health_route(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    let answer = app
        .send(Request::get("/ingest/healthz").body(Body::empty()).unwrap())
        .await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json["status"], "ok");
}

#[laravel::test]
async fn healthz_fails_when_the_database_does_not_answer(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    laravel::db::default_connection().unwrap().close().await;

    let answer = app.send(Request::get("/healthz").body(Body::empty()).unwrap()).await;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.json["status"], "fail");
    assert_eq!(answer.json["database"]["status"], "fail");
}

#[laravel::test]
async fn other_routes_are_not_found_and_get_is_not_allowed(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    // The app has no Rollbar batch route, no deploy route, and no ingest path with no end slash.
    for uri in ["/healthz/x", "/api/1/other/"] {
        let answer = app.send(Request::get(uri).body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}");
    }
    for uri in [
        "/api/1/items/",
        "/api/1/deploy/",
        "/api/1/envelope",
        "/api/1/store",
        "/api/1/item",
    ] {
        let answer = app.send(Request::post(uri).body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(answer.json["error"], "not_found", "{uri}");
    }
    for uri in ["/api/1/envelope/", "/api/1/store/", "/api/1/item/"] {
        let answer = app.send(Request::get(uri).body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED, "{uri}");
    }
}

// ---- Sentry auth ----

#[laravel::test]
async fn sentry_auth_comes_from_three_sources(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let event = serde_json::to_vec(&small_event()).unwrap();

    // The query parameter.
    let answer = app.send(post(&store_uri(), "application/json", event.clone())).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(answer.json["id"].as_str().unwrap().len(), 32);

    // The X-Sentry-Auth header.
    let auth = format!("Sentry sentry_version=7, sentry_client=test/1.0, sentry_key={SENTRY_KEY}");
    let answer = app
        .send(post_with(
            "/api/1/store/",
            &[("content-type", "application/json"), ("x-sentry-auth", &auth)],
            event.clone(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);

    // The DSN of the envelope header.
    let header = json!({"dsn": format!("http://{SENTRY_KEY}@localhost:8080/1")});
    let answer = app
        .send(post(
            "/api/1/envelope/",
            "application/x-sentry-envelope",
            envelope(&header, &small_event()),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);

    // Two sources that match.
    let answer = app
        .send(post_with(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            &[("x-sentry-auth", &auth)],
            envelope(&header, &small_event()),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);
}

#[laravel::test]
async fn sentry_auth_refusals_are_403(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let event = serde_json::to_vec(&small_event()).unwrap();
    let other_auth = format!("Sentry sentry_key={OTHER_PROJECT_KEY}");
    let cases: Vec<(&str, Request<Body>)> = vec![
        ("no source", post("/api/1/store/", "application/json", event.clone())),
        (
            "a key of another project",
            post(
                &format!("/api/1/store/?sentry_key={OTHER_PROJECT_KEY}"),
                "application/json",
                event.clone(),
            ),
        ),
        (
            "a disabled key",
            post(
                &format!("/api/1/store/?sentry_key={DISABLED_KEY}"),
                "application/json",
                event.clone(),
            ),
        ),
        (
            "an unknown key",
            post(
                "/api/1/store/?sentry_key=00000000000000000000000000000000",
                "application/json",
                event.clone(),
            ),
        ),
        (
            "a Rollbar token on a Sentry route",
            post(
                &format!("/api/1/store/?sentry_key={ROLLBAR_SERVER}"),
                "application/json",
                event.clone(),
            ),
        ),
        (
            "two sources that do not match",
            post_with(&store_uri(), &[("x-sentry-auth", &other_auth)], event.clone()),
        ),
        (
            "a DSN that does not match the query",
            post(
                &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
                "text/plain",
                envelope(
                    &json!({"dsn": format!("http://{OTHER_PROJECT_KEY}@localhost/1")}),
                    &small_event(),
                ),
            ),
        ),
        (
            "a DSN of another project",
            post(
                "/api/1/envelope/",
                "text/plain",
                envelope(
                    &json!({"dsn": format!("http://{SENTRY_KEY}@localhost/2")}),
                    &small_event(),
                ),
            ),
        ),
    ];
    for (name, request) in cases {
        let answer = app.send(request).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{name}");
        assert!(answer.json["detail"].is_string(), "{name}");
        assert!(answer.header("x-sentry-error").is_some(), "{name}");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

/// One text for each key that is not valid for the project. A different
/// text for each cause tells a caller with no valid key that a key or a
/// project exists.
const KEY_NOT_VALID: &str = "The key is not valid for this project. The key is unknown, rotated or of another project. Copy the current DSN from the Keys page of the project.";

#[laravel::test]
async fn a_key_that_is_not_valid_gets_one_text_that_names_the_fix(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let event = serde_json::to_vec(&small_event()).unwrap();
    let cases = [
        ("an unknown key", "/api/1/store/?sentry_key=deadbeef".to_owned()),
        (
            "a key of another project",
            format!("/api/1/store/?sentry_key={OTHER_PROJECT_KEY}"),
        ),
        (
            "a project that does not exist",
            format!("/api/999/store/?sentry_key={SENTRY_KEY}"),
        ),
    ];
    for (name, uri) in &cases {
        let answer = app.send(post(uri, "application/json", event.clone())).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{name}");
        assert_eq!(answer.json["detail"], KEY_NOT_VALID, "{name}");
        assert_eq!(answer.header("x-sentry-error"), Some(KEY_NOT_VALID), "{name}");
    }

    // A rotated key: the keys page gives the key a new public key.
    app.exec("UPDATE project_keys SET public_key = '00000000000000000000000000000001' WHERE id = 1")
        .await;
    app.reload().await;
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.json["detail"], KEY_NOT_VALID);
    assert_eq!(app.state.spool().pending(), 0);
}

#[laravel::test]
async fn a_key_of_a_deleted_project_gets_the_same_refusal_as_an_unknown_key(laravel: Application) {
    // The purge job stays in the fake queue, so the project row stays with `deleted_at` set.
    let _queue = laravel::queue::fake();
    let app = TestApp::new(&laravel).await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    let event = serde_json::to_vec(&small_event()).unwrap();
    let unknown = app
        .send(post("/api/1/store/?sentry_key=deadbeef", "application/json", event))
        .await;

    let project = app::models::Project::find(app::models::ProjectId::new(1))
        .await
        .unwrap()
        .expect("project 1");
    app::actions::delete_project::start_delete(&project).await.unwrap();
    assert_eq!(
        app.count("SELECT COUNT(*) FROM projects WHERE id = 1 AND deleted_at IS NOT NULL")
            .await,
        1
    );
    // The 5-second check sees the change and loads the keys again.
    assert!(app.state.keys().refresh().await.unwrap());

    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, unknown.status);
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.json["detail"], unknown.json["detail"]);
    assert_eq!(answer.json["detail"], KEY_NOT_VALID);
    assert_eq!(answer.header("x-sentry-error"), unknown.header("x-sentry-error"));
    assert_eq!(app.state.spool().pending(), 1, "only the event from before the delete");
}

#[laravel::test]
async fn the_key_cache_reloads_when_a_key_changes(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);

    app.exec("UPDATE project_keys SET is_active = false, updated_at = '2026-12-11 10:00:05' WHERE id = 1")
        .await;
    assert!(app.state.keys().refresh().await.unwrap());
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::FORBIDDEN);

    // The next check loads one more time, for a change in the same second as the load. After
    // that, with no change, the cache does not load again.
    assert!(app.state.keys().refresh().await.unwrap());
    assert!(!app.state.keys().refresh().await.unwrap());
}

/// `updated_at` has whole seconds. A key change in the same second as a load of the key cache,
/// after the load, does not change `MAX(updated_at)` or the row count. The next check of the
/// cache must still load the change, and the next request must get the new rate limit.
#[laravel::test]
async fn a_key_change_in_the_same_second_as_a_reload_is_seen(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let second = "2026-12-11 10:00:07";

    app.exec(&format!(
        "UPDATE project_keys SET rate_limit_per_minute = 100, updated_at = '{second}' WHERE id = 1"
    ))
    .await;
    assert!(app.state.keys().refresh().await.unwrap(), "a new stamp loads the keys");

    // In the same second, after the load, the limit of the key changes to 1 event each minute.
    app.exec(&format!(
        "UPDATE project_keys SET rate_limit_per_minute = 1, updated_at = '{second}' WHERE id = 1"
    ))
    .await;
    assert!(
        app.state.keys().refresh().await.unwrap(),
        "the next check loads the keys again"
    );

    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("60::key"));

    // Nothing changed after that load, so the cache does not load again.
    assert!(!app.state.keys().refresh().await.unwrap());
}

// ---- Rollbar auth and answers ----

fn rollbar_item(platform: &str) -> Value {
    json!({"data": {
        "environment": "production",
        "platform": platform,
        "language": "python 3.13.1",
        "body": {"message": {"body": "Hello"}}
    }})
}

fn item_request(token: Option<&str>, item: &Value) -> Request<Body> {
    let mut headers = vec![("content-type", "application/json")];
    if let Some(token) = token {
        headers.push(("x-rollbar-access-token", token));
    }
    post_with("/api/1/item/", &headers, serde_json::to_vec(item).unwrap())
}

#[laravel::test]
async fn rollbar_answers_follow_the_rollbar_api(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    let answer = app
        .send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")))
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json["err"], 0);
    assert!(answer.json["result"]["id"].is_null());
    assert_eq!(answer.json["result"]["uuid"].as_str().unwrap().len(), 36);

    // The uuid of the item comes back as the client sent it.
    let mut item = rollbar_item("linux");
    item["data"]["uuid"] = json!("B7E3A1D2-5C4F-4E8A-9B6D-0F1E2D3C4B5A");
    let answer = app.send(item_request(Some(ROLLBAR_SERVER), &item)).await;
    assert_eq!(answer.json["result"]["uuid"], "B7E3A1D2-5C4F-4E8A-9B6D-0F1E2D3C4B5A");

    // The token in the body.
    let mut item = rollbar_item("linux");
    item["access_token"] = json!(ROLLBAR_SERVER);
    let answer = app.send(item_request(None, &item)).await;
    assert_eq!(answer.status, StatusCode::OK);

    let linux = rollbar_item("linux");
    let cases: Vec<(&str, Request<Body>, StatusCode)> = vec![
        ("no token", item_request(None, &linux), StatusCode::UNAUTHORIZED),
        (
            "not a token",
            item_request(Some("abc"), &linux),
            StatusCode::UNAUTHORIZED,
        ),
        (
            "an unknown token",
            item_request(Some("00000000000000000000000000000000"), &linux),
            StatusCode::FORBIDDEN,
        ),
        (
            "a disabled token",
            item_request(Some(ROLLBAR_DISABLED), &linux),
            StatusCode::FORBIDDEN,
        ),
        (
            "a Sentry key",
            item_request(Some(SENTRY_KEY), &linux),
            StatusCode::FORBIDDEN,
        ),
        (
            "a client token and a server platform",
            item_request(Some(ROLLBAR_CLIENT), &linux),
            StatusCode::FORBIDDEN,
        ),
        (
            "no data",
            item_request(Some(ROLLBAR_SERVER), &json!({"payload": 1})),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "no body",
            item_request(Some(ROLLBAR_SERVER), &json!({"data": {"environment": "x"}})),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "not JSON",
            post_with("/api/1/item/", &[("x-rollbar-access-token", ROLLBAR_SERVER)], "{nope"),
            StatusCode::BAD_REQUEST,
        ),
    ];
    for (name, request, status) in cases {
        let answer = app.send(request).await;
        assert_eq!(answer.status, status, "{name}: {}", answer.json);
        assert_eq!(answer.json["err"], 1, "{name}");
        assert!(answer.json["message"].is_string(), "{name}");
    }

    // A client token accepts each client platform.
    for platform in ["browser", "android", "ios", "flash", "client"] {
        let answer = app
            .send(item_request(Some(ROLLBAR_CLIENT), &rollbar_item(platform)))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{platform}");
    }
}

#[laravel::test]
async fn the_spool_does_not_keep_the_rollbar_token(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let mut item = rollbar_item("linux");
    item["access_token"] = json!(ROLLBAR_SERVER);
    let answer = app.send(item_request(None, &item)).await;
    assert_eq!(answer.status, StatusCode::OK);

    for entry in std::fs::read_dir(app.spool_dir()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(
            !bytes
                .windows(ROLLBAR_SERVER.len())
                .any(|w| w == ROLLBAR_SERVER.as_bytes()),
            "the spool has the token"
        );
    }
    assert_eq!(app.process().await, 1);
}

// ---- Encodings ----

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn brotli(data: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut writer = brotli::CompressorWriter::new(&mut output, 4096, 5, 22);
        writer.write_all(data).unwrap();
    }
    output
}

fn zstd(data: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
}

/// A content coding and its encoder.
type Encoder = (&'static str, fn(&[u8]) -> Vec<u8>);

#[laravel::test]
async fn each_content_encoding_is_decoded(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let encoders: [Encoder; 5] = [
        ("identity", |d| d.to_vec()),
        ("gzip", gzip),
        ("deflate", deflate),
        ("br", brotli),
        ("zstd", zstd),
    ];
    for (encoding, encode) in encoders {
        let id = new_id();
        let body = envelope(&json!({}), &json!({"event_id": id, "message": encoding}));
        let answer = app
            .send(post_with(
                &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
                &[
                    ("content-type", "application/x-sentry-envelope"),
                    ("content-encoding", encoding),
                ],
                encode(&body),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{encoding}: {}", answer.json);
        assert_eq!(answer.json["id"], id, "{encoding}");
    }

    let answer = app
        .send(post_with(&store_uri(), &[("content-encoding", "lzma")], "{}"))
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);

    assert_eq!(app.process().await, 5);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 5);
}

// ---- Content types ----

#[laravel::test]
async fn each_content_type_is_read(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let envelope_body = |text: &str| envelope(&json!({}), &json!({"message": text}));
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let rollbar = |text: &str| {
        serde_json::to_vec(&json!({
            "access_token": ROLLBAR_SERVER,
            "data": {"body": {"message": {"body": text}}}
        }))
        .unwrap()
    };

    let requests = vec![
        post(&uri, "application/x-sentry-envelope", envelope_body("envelope")),
        post(&uri, "text/plain;charset=UTF-8", envelope_body("text")),
        post(&uri, "application/x-www-form-urlencoded", envelope_body("form")),
        post(
            &uri,
            "multipart/form-data; boundary=B0",
            [
                b"--B0\r\nContent-Disposition: form-data; name=\"envelope\"\r\n\r\n".to_vec(),
                envelope_body("multipart"),
                b"\r\n--B0--\r\n".to_vec(),
            ]
            .concat(),
        ),
        post(&store_uri(), "application/json", r#"{"message":"store"}"#),
        post(
            "/api/1/item/",
            "application/x-www-form-urlencoded",
            format!(
                "payload={}",
                form_urlencoded::byte_serialize(&rollbar("form")).collect::<String>()
            ),
        ),
        post(
            "/api/1/item/",
            "multipart/form-data; boundary=B1",
            [
                b"--B1\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n".to_vec(),
                rollbar("multipart"),
                b"\r\n--B1--\r\n".to_vec(),
            ]
            .concat(),
        ),
    ];
    let total = requests.len();
    for request in requests {
        let uri = request.uri().to_string();
        let answer = app.send(request).await;
        assert_eq!(answer.status, StatusCode::OK, "{uri}: {}", answer.json);
    }
    assert_eq!(app.process().await, total);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, total as i64);
}

#[laravel::test]
async fn other_envelope_items_are_accepted_and_dropped(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let id = new_id();
    let body = format!(
        "{{\"event_id\":\"{id}\"}}\n{{\"type\":\"attachment\",\"length\":5,\"filename\":\"a.txt\"}}\nhello\n{{\"type\":\"session\"}}\n{{\"sid\":\"x\"}}\n{{\"type\":\"client_report\"}}\n{{\"discarded_events\":[{{\"reason\":\"queue_overflow\",\"category\":\"error\",\"quantity\":4}}]}}\n"
    );
    let answer = app
        .send(post(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            "application/x-sentry-envelope",
            body,
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json["id"], id);
    assert_eq!(app.process().await, 0);

    let health = health(&app).await;
    assert_eq!(health["ingest"]["totals"]["items_dropped"], 3);
    assert_eq!(health["ingest"]["totals"]["client_discarded"], 4);
}

#[laravel::test]
async fn bad_bodies_are_400(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    for body in ["not json\n", "{}\n[1]\n", "{}\n{\"type\":\"event\"}\nnot json\n"] {
        let answer = app.send(post(&uri, "text/plain", body)).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{body}");
    }
    let answer = app.send(post(&store_uri(), "application/json", "[1, 2]")).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
}

#[laravel::test]
async fn a_broken_envelope_is_400_with_each_content_type(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let header = "The envelope is not valid: the envelope header is not a JSON object.";
    let empty = "The envelope is not valid: the envelope is empty.";
    let no_items =
        "The envelope is not valid: the envelope has no items. To send one event as JSON, use the /store/ endpoint.";
    let cases = [
        ("not json\nfoo", header),
        ("\n{\"type\":\"event\"}\n{}\n", header),
        ("", empty),
        ("\n", empty),
        (r#"{"message":"hi"}"#, no_items),
        ("{}\n", no_items),
    ];
    for content_type in [
        "application/x-www-form-urlencoded",
        "application/x-sentry-envelope",
        "text/plain",
        "application/json",
    ] {
        for (body, detail) in cases {
            let answer = app.send(post(&uri, content_type, body)).await;
            assert_eq!(
                answer.status,
                StatusCode::BAD_REQUEST,
                "{content_type} {body:?}: {}",
                answer.json
            );
            assert_eq!(answer.json["detail"], detail, "{content_type} {body:?}");
            assert_eq!(answer.header("x-sentry-error"), Some(detail), "{content_type} {body:?}");
        }
    }
    assert_eq!(app.state.spool().pending(), 0);
}

// ---- CORS ----

#[laravel::test]
async fn cors_preflight_and_headers(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for uri in ["/api/1/envelope/", "/api/1/store/", "/api/1/item/"] {
        let answer = app
            .send(
                Request::options(uri)
                    .header("origin", "https://shop.example.com")
                    .header("access-control-request-method", "POST")
                    .header(
                        "access-control-request-headers",
                        "content-type, x-rollbar-access-token, signal",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{uri}");
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
        assert!(answer.header("access-control-allow-methods").unwrap().contains("POST"));
        assert_eq!(
            answer.header("access-control-allow-headers"),
            Some("content-type, x-rollbar-access-token, signal")
        );
        assert_eq!(answer.header("access-control-max-age"), Some("3600"));
    }

    // With no requested headers, the answer lists the SDK headers.
    let answer = app
        .send(Request::options("/api/1/envelope/").body(Body::empty()).unwrap())
        .await;
    let allowed = answer.header("access-control-allow-headers").unwrap();
    for header in [
        "x-sentry-auth",
        "content-type",
        "content-encoding",
        "x-rollbar-access-token",
    ] {
        assert!(allowed.contains(header), "{header}");
    }

    // A POST answer, also an error answer, has the CORS headers.
    let answer = app.send(post("/api/1/store/", "text/plain", "{}")).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.header("access-control-allow-origin"), Some("*"));
    assert!(
        answer
            .header("access-control-expose-headers")
            .unwrap()
            .contains("x-sentry-rate-limits")
    );
}

// ---- Limits ----

#[laravel::test]
async fn large_bodies_are_413(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let big = "x".repeat(1_100_000);

    let event = serde_json::to_vec(&json!({"message": big})).unwrap();
    let answer = app.send(post(&store_uri(), "application/json", event)).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "store");

    let answer = app
        .send(post(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            "text/plain",
            envelope(&json!({}), &json!({"message": big})),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "envelope event");

    let item = json!({"data": {"body": {"message": {"body": big}}}});
    let answer = app.send(item_request(Some(ROLLBAR_SERVER), &item)).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "item");
    assert_eq!(answer.json["err"], 1);

    // A small gzip body that decodes to more than the limit.
    let bomb = gzip(&vec![b' '; 2 * 1024 * 1024]);
    assert!(bomb.len() < 10_000);
    let answer = app
        .send(post_with(&store_uri(), &[("content-encoding", "gzip")], bomb))
        .await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "gzip bomb");

    assert_eq!(app.state.spool().pending(), 0);
}

// ---- Early answers read the whole body ----

/// A body of 8 chunks: `first`, 6 chunks of 64 KiB of spaces, and `last`.
/// It counts the chunks that the server read. NGINX streams the body to
/// the ingest. If the ingest answers before it reads the body to the end,
/// NGINX gives the SDK a 502.
fn counted_body(first: &'static str, last: &'static str) -> (Body, Arc<AtomicUsize>) {
    let read = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&read);
    let chunks = (0..8).map(move |index| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok::<_, std::io::Error>(match index {
            0 => bytes::Bytes::from_static(first.as_bytes()),
            7 => bytes::Bytes::from_static(last.as_bytes()),
            _ => bytes::Bytes::from(vec![b' '; 64 * 1024]),
        })
    });
    (Body::from_stream(futures_util::stream::iter(chunks)), read)
}

#[laravel::test]
async fn an_early_answer_comes_after_the_whole_body(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 1 WHERE id = 1")
        .await;
    app.reload().await;
    send_event(&app, &small_event()).await;

    let cases = [
        (
            "/api/1/store/".to_owned(),
            r#"{"message": "x", "pad": ""#,
            r#""}"#,
            StatusCode::FORBIDDEN,
        ),
        (
            "/api/1/envelope/?sentry_key=00000000000000000000000000000000".to_owned(),
            "{}\n{\"type\":\"attachment\"}\n",
            "\n",
            StatusCode::FORBIDDEN,
        ),
        (
            "/api/1/item/".to_owned(),
            r#"{"data": {"body": {}}, "pad": ""#,
            r#""}"#,
            StatusCode::UNAUTHORIZED,
        ),
        (
            store_uri(),
            r#"{"message": "x", "pad": ""#,
            r#""}"#,
            StatusCode::TOO_MANY_REQUESTS,
        ),
    ];
    for (uri, first, last, status) in cases {
        let (body, read) = counted_body(first, last);
        let answer = app
            .send(
                Request::post(&uri)
                    .header("content-type", "text/plain")
                    .body(body)
                    .unwrap(),
            )
            .await;
        assert_eq!(answer.status, status, "{uri}: {}", answer.json);
        assert_eq!(
            read.load(Ordering::SeqCst),
            8,
            "{uri}: the server answered before it read the whole body"
        );
    }
}

// ---- Rate limits ----

#[laravel::test]
async fn a_key_over_its_limit_gets_429(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 2 WHERE id IN (1, 2)")
        .await;
    app.reload().await;

    for _ in 0..2 {
        assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    }
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("retry-after"), Some("30"));
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("30::key"));

    // Rollbar has its own headers.
    for _ in 0..2 {
        let answer = app
            .send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")))
            .await;
        assert_eq!(answer.status, StatusCode::OK);
    }
    let answer = app
        .send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.json["err"], 1);
    assert_eq!(answer.header("x-rate-limit-limit"), Some("2"));
    assert_eq!(answer.header("x-rate-limit-remaining"), Some("0"));
    assert_eq!(answer.header("retry-after"), Some("30"));
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("30"));
    let reset: i64 = answer.header("x-rate-limit-reset").unwrap().parse().unwrap();
    assert_eq!(reset, time(T0).timestamp() + 30);

    // 30 seconds later the key has one event again.
    app.set_time("2026-12-11T10:00:30Z");
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);

    assert_eq!(health(&app).await["ingest"]["last_minute"]["rate_limited"], 2);
}

#[laravel::test]
async fn the_rollbar_429_headers_give_the_same_wait(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE projects SET rate_limit_per_minute = 3 WHERE id = 1")
        .await;
    app.reload().await;
    let send = || app.send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")));
    for _ in 0..3 {
        assert_eq!(send().await.status, StatusCode::OK);
    }
    let answer = send().await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    // One event comes back each 20 seconds.
    assert_eq!(answer.header("retry-after"), Some("20"));
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("20"));
    let reset: i64 = answer.header("x-rate-limit-reset").unwrap().parse().unwrap();
    assert_eq!(reset, time(T0).timestamp() + 20);
}

#[laravel::test]
async fn the_project_limit_applies_to_all_its_keys(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE projects SET rate_limit_per_minute = 1 WHERE id = 1")
        .await;
    app.reload().await;

    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    let answer = app
        .send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("60::project"));
}

#[laravel::test]
async fn a_full_spool_answers_429(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.spool_max_bytes = 100)
        .await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);

    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("retry-after"), Some("10"));
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("10::organization"));

    let answer = app
        .send(item_request(Some(ROLLBAR_SERVER), &rollbar_item("linux")))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("10"));
}

/// A full spool answers 429 before the handler reads or decodes the body, on each route and for
/// each place of the key. A body that is not valid gzip shows it: the decode would answer 400. The
/// answers and the headers are the same as after a write to a full spool.
#[laravel::test]
async fn a_full_spool_answers_429_before_the_decode(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.spool_max_bytes = 100)
        .await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    let decoded = app.state.metrics().decoded_bytes.total();
    let not_gzip = b"this is not gzip".to_vec();
    let sentry_full = |answer: &Answer, route: &str| {
        assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{route}: {}", answer.text);
        assert_eq!(answer.header("retry-after"), Some("10"), "{route}");
        assert_eq!(
            answer.header("x-sentry-rate-limits"),
            Some("10::organization"),
            "{route}"
        );
        assert_eq!(
            answer.json["detail"], "The server has too many events to write. Send again later.",
            "{route}"
        );
    };

    let headers = [("content-type", "application/json"), ("content-encoding", "gzip")];
    let answer = app.send(post_with(&store_uri(), &headers, not_gzip.clone())).await;
    sentry_full(&answer, "store");

    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let headers = [
        ("content-type", "application/x-sentry-envelope"),
        ("content-encoding", "gzip"),
    ];
    let answer = app.send(post_with(&uri, &headers, not_gzip.clone())).await;
    sentry_full(&answer, "envelope with the key in the query");

    // With the key only in the DSN, the handler does not read the first bytes either.
    let header = json!({ "dsn": format!("https://{SENTRY_KEY}@example.com/1") });
    let answer = app
        .send(post(
            "/api/1/envelope/",
            "text/plain",
            envelope(&header, &small_event()),
        ))
        .await;
    sentry_full(&answer, "envelope with the key in the DSN");

    let headers = [
        ("content-type", "application/json"),
        ("content-encoding", "gzip"),
        ("x-rollbar-access-token", ROLLBAR_SERVER),
    ];
    let answer = app.send(post_with("/api/1/item/", &headers, not_gzip)).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.text);
    assert_eq!(answer.json["err"], 1);
    assert_eq!(
        answer.json["message"],
        "The server has too many items to write. Send again later."
    );
    assert_eq!(answer.header("retry-after"), Some("10"));
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("10"));

    // A token in the body needs the decode, so the full spool answers first.
    let mut item = rollbar_item("linux");
    item["access_token"] = json!(ROLLBAR_SERVER);
    let answer = app.send(item_request(None, &item)).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.text);
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("10"));

    assert_eq!(
        app.state.metrics().decoded_bytes.total(),
        decoded,
        "no body was decoded"
    );
}

// ---- Behaviors that the standalone ingest did not test ----

#[laravel::test]
async fn the_authorization_header_gives_the_sentry_key(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let answer = app
        .send(post_with(
            "/api/1/store/",
            &[
                ("content-type", "application/json"),
                (
                    "authorization",
                    &format!("Sentry sentry_version=7, sentry_key={SENTRY_KEY}"),
                ),
            ],
            serde_json::to_vec(&small_event()).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
}

#[laravel::test]
async fn a_project_id_that_is_not_a_number_is_404(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for uri in ["/api/abc/store/", "/api/abc/envelope/"] {
        let answer = app
            .send(post(
                &format!("{uri}?sentry_key={SENTRY_KEY}"),
                "application/json",
                serde_json::to_vec(&small_event()).unwrap(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(answer.json["detail"], "The project id is not a number.", "{uri}");
        assert_eq!(
            answer.header("x-sentry-error"),
            Some("The project id is not a number."),
            "{uri}"
        );
    }
}

#[laravel::test]
async fn a_legacy_store_body_of_base64_zlib_is_read(laravel: Application) {
    use base64::Engine;

    let mut app = TestApp::new(&laravel).await;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&serde_json::to_vec(&small_event()).unwrap()).unwrap();
    let body = base64::engine::general_purpose::STANDARD.encode(encoder.finish().unwrap());
    let answer = app.send(post(&store_uri(), "application/octet-stream", body)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(app.process().await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
}

#[laravel::test]
async fn a_limit_of_0_refuses_each_event_with_a_wait_of_60_seconds(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 0 WHERE id = 1")
        .await;
    app.reload().await;
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("retry-after"), Some("60"));
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("60::key"));
}

/// v0.4.0 gives each project a rustybar server key and browser key. The v1 endpoint comes in a
/// later change. Until then, and also after it, a rustybar key opens no Sentry or Rollbar route.
#[laravel::test]
async fn a_rustybar_key_opens_no_legacy_route(laravel: Application) {
    const SERVER_KEY: &str = "rbs_0123456789abcdef0123456789abcdef";
    const BROWSER_KEY: &str = "rbp_fedcba9876543210fedcba9876543210";
    let app = TestApp::new(&laravel).await;
    let at = "'2026-12-11 09:00:00'";
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Server key', 'rustybar', '{SERVER_KEY}', 'server', true, {at}, {at}),
        (1, 'Browser key', 'rustybar', '{BROWSER_KEY}', 'browser', true, {at}, {at})"
    ))
    .await;
    app.reload().await;
    let event = serde_json::to_vec(&small_event()).unwrap();

    for key in [SERVER_KEY, BROWSER_KEY] {
        let answers = [
            (
                "Sentry store",
                app.send(post(
                    &format!("/api/1/store/?sentry_key={key}"),
                    "application/json",
                    event.clone(),
                ))
                .await,
            ),
            (
                "Rollbar item, server platform",
                app.send(item_request(Some(key), &rollbar_item("linux"))).await,
            ),
            (
                "Rollbar item, browser platform",
                app.send(item_request(Some(key), &rollbar_item("browser"))).await,
            ),
        ];

        for (route, answer) in answers {
            assert!(
                matches!(answer.status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
                "{route} with a {} key: {}",
                &key[..4],
                answer.status
            );
        }
    }
    assert_eq!(app.state.spool().pending(), 0);
}
