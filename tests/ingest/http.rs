//! The HTTP layer: the health route, the removed Sentry and Rollbar routes, the key cache, the
//! encodings and the early answers. `batch.rs` has the other tests of the v1 route.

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

fn small_event() -> Value {
    json!({"message": "Hello", "platform": "python"})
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

/// v0.9.0 removed the Sentry and Rollbar routes. A request to one of them gets the normal 404 of
/// the app, and the spool gets nothing.
#[laravel::test]
async fn the_removed_sentry_and_rollbar_routes_are_not_found(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let event = serde_json::to_vec(&small_event()).unwrap();
    for uri in [
        format!("/api/1/store/?sentry_key={OLD_SENTRY_KEY}"),
        format!("/api/1/envelope/?sentry_key={OLD_SENTRY_KEY}"),
        "/api/1/item/".to_owned(),
        "/api/1/items/".to_owned(),
        "/api/1/deploy/".to_owned(),
    ] {
        let answer = app
            .send(post_with(
                &uri,
                &[
                    ("content-type", "application/json"),
                    ("x-rollbar-access-token", OLD_ROLLBAR_TOKEN),
                ],
                event.clone(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}: {}", answer.text);
        assert!(answer.header("deprecation").is_none(), "{uri}");
    }
    for uri in ["/healthz/x", "/api/1/other/"] {
        let answer = app.send(Request::get(uri).body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

/// The key of an old Sentry or Rollbar row does not open the v1 route.
#[laravel::test]
async fn an_old_sentry_or_rollbar_key_opens_no_route(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for key in [OLD_SENTRY_KEY, OLD_ROLLBAR_TOKEN] {
        let answer = app.send(batch_request(key, &[small_event()])).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.text);
        assert_eq!(answer.json["error"]["code"], "malformed_key");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

#[laravel::test]
async fn a_key_of_a_deleted_project_gets_the_same_refusal_as_an_unknown_key(laravel: Application) {
    // The purge job stays in the fake queue, so the project row stays with `deleted_at` set.
    let _queue = laravel::queue::fake();
    let app = TestApp::new(&laravel).await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::ACCEPTED);
    let unknown = app
        .send(batch_request("mts_ffffffffffffffffffffffffffffffff", &[small_event()]))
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
    assert_eq!(answer.json["error"]["code"], unknown.json["error"]["code"]);
    assert_eq!(answer.json["error"]["message"], unknown.json["error"]["message"]);
    assert_eq!(app.state.spool().pending(), 1, "only the event from before the delete");
}

#[laravel::test]
async fn the_key_cache_reloads_when_a_key_changes(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::ACCEPTED);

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

    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::ACCEPTED);
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("ratelimit-limit"), Some("1"));

    // Nothing changed after that load, so the cache does not load again.
    assert!(!app.state.keys().refresh().await.unwrap());
}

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
    let authorization = format!("Bearer {INGEST_KEY}");
    for (encoding, encode) in encoders {
        let body = batch(&[json!({"event_id": new_id(), "message": encoding})]);
        let answer = app
            .send(post_with(
                BATCH_URI,
                &[
                    ("content-type", "application/json"),
                    ("content-encoding", encoding),
                    ("authorization", &authorization),
                ],
                encode(&body),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::ACCEPTED, "{encoding}: {}", answer.json);
    }

    let answer = app
        .send(post_with(
            BATCH_URI,
            &[("content-encoding", "lzma"), ("authorization", &authorization)],
            "{}",
        ))
        .await;
    assert_eq!(answer.status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{}", answer.text);

    assert_eq!(app.process().await, 5);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 5);
}

/// NGINX streams the body to the ingest. If the ingest answers before it reads the body to the
/// end, NGINX gives the SDK a 502.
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
        (None, StatusCode::UNAUTHORIZED),
        (Some("mts_ffffffffffffffffffffffffffffffff"), StatusCode::FORBIDDEN),
        (Some(INGEST_KEY), StatusCode::TOO_MANY_REQUESTS),
    ];
    for (key, status) in cases {
        let (body, read) = counted_body(r#"{"items": [], "pad": ""#, r#""}"#);
        let mut request = Request::post(BATCH_URI).header("content-type", "application/json");
        if let Some(key) = key {
            request = request.header("authorization", format!("Bearer {key}"));
        }
        let answer = app.send(request.body(body).unwrap()).await;
        assert_eq!(answer.status, status, "{key:?}: {}", answer.json);
        assert_eq!(
            read.load(Ordering::SeqCst),
            8,
            "{key:?}: the server answered before it read the whole body"
        );
    }
}
