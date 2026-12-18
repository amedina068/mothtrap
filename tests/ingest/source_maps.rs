//! The source maps in the worker: the lookup by release and URL (the Mothtrap browser SDK), the
//! lookup by debug id (the Sentry JavaScript SDKs), `last_used_at`, the frames with no map, a map
//! that does not parse, and one batch with a 5 MB map.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::fmt::Write as _;
use std::time::Instant;

use crate::ingest_support::*;
use app::actions::project_keys::digest;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const URI: &str = "/api/ingest/v1/batch";
const SERVER_KEY: &str = "mts_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b";
const URL: &str = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
const DEBUG_ID: &str = "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4";
const AT: &str = "'2026-12-11 09:00:00'";

async fn with_key(laravel: &Application) -> TestApp {
    let app = TestApp::new(laravel).await;
    let server = digest(SERVER_KEY).unwrap();
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Server key', 'rustybar', '{}', 'server', true, {AT}, {AT})",
        server.as_str(),
    ))
    .await;
    app.reload().await;
    app
}

/// Stores a map for the release of project 1, as the upload does: a row and a file named by the
/// SHA-256 of the content.
async fn upload(app: &TestApp, release: &str, source_file: &str, debug_id: Option<&str>, content: &[u8]) -> i64 {
    let sha256 = app::services::source_maps::sha256(content);
    let folder = app.source_map_dir().join("1");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{sha256}.map")), content).unwrap();
    app.exec(&format!(
        "INSERT INTO releases (project_id, version, created_at, updated_at) VALUES (1, '{release}', {AT}, {AT}) \
         ON CONFLICT (project_id, version) DO NOTHING"
    ))
    .await;
    let debug_id = debug_id.map_or_else(|| "NULL".to_owned(), |id| format!("'{id}'"));
    app.exec(&format!(
        "INSERT INTO source_maps (project_id, release_id, name, source_file, debug_id, sha256, size, created_at, updated_at) \
         SELECT 1, id, '{source_file}.map', '{source_file}', {debug_id}, '{sha256}', {}, {AT}, {AT} \
         FROM releases WHERE project_id = 1 AND version = '{release}'",
        content.len()
    ))
    .await;
    app.count(&format!("SELECT MAX(id) FROM source_maps WHERE sha256 = '{sha256}'"))
        .await
}

fn fixture_map() -> Vec<u8> {
    fixture("source-maps/dist/app-3f9c2a1b.js.map")
}

/// The frames of `tests/fixtures/source-maps/stack.txt` in the order of the protocol v1: newest
/// first, as the Mothtrap browser SDK sends them.
fn browser_frames(url: &str) -> Value {
    let frame = |function: Option<&str>, column: u64| {
        let mut frame = json!({ "file": url, "abs_path": url, "line": 1, "column": column });
        if let Some(function) = function {
            frame["function"] = json!(function);
        }
        frame
    };
    json!([
        frame(Some("e"), 48),
        frame(None, 134),
        { "function": "Array.map" },
        frame(Some("t"), 127),
        frame(Some("n"), 161),
        frame(None, 213),
        frame(None, 236),
    ])
}

fn browser_event(id: &str, release: &str, url: &str) -> Value {
    json!({
        "type": "event",
        "id": id,
        "data": {
            "timestamp": "2026-12-11T09:59:59.500Z",
            "level": "error",
            "platform": "javascript",
            "release": release,
            "exceptions": [{
                "type": "Error",
                "message": "Card declined for order 7",
                "mechanism": {"type": "onerror", "handled": false},
                "frames": browser_frames(url),
            }],
        }
    })
}

async fn send_batch(app: &TestApp, items: &[Value]) {
    let body = json!({
        "sent_at": "2026-12-11T09:59:59.900Z",
        "sdk": {"name": "mothtrap.javascript.browser", "version": "0.1.0"},
        "items": items,
    });
    let answer = app
        .send(post_with(
            URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &format!("Bearer {SERVER_KEY}")),
            ],
            serde_json::to_vec(&body).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
}

fn top_frame(payload: &Value) -> &Value {
    let frames = payload["exception"]["values"][0]["stacktrace"]["frames"]
        .as_array()
        .unwrap();
    frames.last().unwrap()
}

#[laravel::test]
async fn a_browser_event_gets_the_original_frames_from_the_map_of_its_release(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let map_id = upload(
        &app,
        "shop@1.4.0",
        "~/build/assets/app-3f9c2a1b.js",
        None,
        &fixture_map(),
    )
    .await;
    let id = "6e2b9d4a-8c1f-4a7e-b3d5-2f0c9e8a7b61";

    send_batch(&app, &[browser_event(id, "shop@1.4.0", URL)]).await;
    assert_eq!(app.process().await, 1);

    let payload = app.payload(id).await;
    let top = top_frame(&payload);
    assert_eq!(
        top["filename"], "src/checkout.js",
        "the original path, for the code links"
    );
    assert_eq!(top["abs_path"], URL, "the bundle URL stays");
    assert_eq!(top["function"], "chargeCard");
    assert_eq!(top["lineno"], 3);
    assert_eq!(
        top["context_line"],
        "        throw new Error(`Card declined for order ${order.id}`);"
    );
    let raw = payload["exception"]["values"][0]["raw_stacktrace"]["frames"]
        .as_array()
        .unwrap();
    assert_eq!(raw.last().unwrap()["colno"], 48);
    assert_eq!(raw.last().unwrap()["function"], "e");

    let culprit = app.text("SELECT culprit FROM issues").await.unwrap();
    assert!(
        culprit.contains("chargeCard"),
        "the culprit reads the original frame: {culprit}"
    );
    let used = app
        .count(&format!(
            "SELECT COUNT(*) FROM source_maps WHERE id = {map_id} AND last_used_at IS NOT NULL"
        ))
        .await;
    assert_eq!(used, 1, "the worker writes last_used_at");
}

#[laravel::test]
async fn two_builds_of_the_same_code_make_one_issue(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let other = "https://shop.example.com/build/assets/app-77aa00ff.js";
    upload(
        &app,
        "shop@1.4.0",
        "~/build/assets/app-3f9c2a1b.js",
        None,
        &fixture_map(),
    )
    .await;
    upload(
        &app,
        "shop@1.5.0",
        "~/build/assets/app-77aa00ff.js",
        None,
        &fixture_map(),
    )
    .await;

    send_batch(
        &app,
        &[
            browser_event("0b4e8d2a-1f3c-4a5e-9b7d-6c8e0f2a4b61", "shop@1.4.0", URL),
            browser_event("1c5f9e3b-2a4d-4b6f-8c9e-7d9f1a3b5c72", "shop@1.5.0", other),
        ],
    )
    .await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
}

#[laravel::test]
async fn a_sentry_event_finds_its_map_by_the_debug_id(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    upload(&app, "other@9.9.9", "~/other.js", Some(DEBUG_ID), &fixture_map()).await;
    let id = new_id();
    let frame = |function: Option<&str>, column: u64| {
        let mut frame = json!({ "abs_path": URL, "filename": URL, "lineno": 1, "colno": column });
        if let Some(function) = function {
            frame["function"] = json!(function);
        }
        frame
    };
    let event = json!({
        "event_id": id,
        "platform": "javascript",
        "exception": { "values": [{
            "type": "Error",
            "value": "Card declined for order 7",
            "stacktrace": { "frames": [frame(Some("t"), 127), frame(None, 134), frame(Some("e"), 48)] }
        }] },
        "debug_meta": { "images": [{ "type": "sourcemap", "code_file": URL, "debug_id": DEBUG_ID }] },
    });

    let answer = send_event(&app, &event).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    assert_eq!(app.process().await, 1);

    let payload = app.payload(&uuid::Uuid::parse_str(&id).unwrap().to_string()).await;
    assert_eq!(top_frame(&payload)["filename"], "src/checkout.js");
    assert_eq!(top_frame(&payload)["function"], "chargeCard");
    assert_eq!(payload["debug_meta"]["images"][0]["debug_id"], DEBUG_ID);
}

#[laravel::test]
async fn with_no_map_or_a_broken_map_the_frames_stay_minified(laravel: Application) {
    let mut app = with_key(&laravel).await;
    upload(
        &app,
        "shop@2.0.0",
        "~/build/assets/app-3f9c2a1b.js",
        None,
        b"{\"version\":3,\"mappings\":42}",
    )
    .await;
    let missing = "2d6a0f4c-3b5e-4c7a-9d0f-8e0a2b4c6d83";
    let broken = "3e7b1a5d-4c6f-4d8b-8e1a-9f1b3c5d7e94";

    send_batch(
        &app,
        &[
            browser_event(missing, "shop@1.0.0", URL),
            browser_event(broken, "shop@2.0.0", URL),
        ],
    )
    .await;
    assert_eq!(app.process().await, 2);

    for id in [missing, broken] {
        let payload = app.payload(id).await;
        assert_eq!(top_frame(&payload)["filename"], URL);
        assert_eq!(top_frame(&payload)["colno"], 48);
        assert!(payload["exception"]["values"][0].get("raw_stacktrace").is_none());
    }
}

/// One batch of 100 events with a map of about 5 MB. The bound is loose for a debug build on a busy
/// CI runner: the PR gives the numbers of a release build.
#[laravel::test]
async fn one_batch_with_a_5_mb_map(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let lines = 72_000;
    let mut source = String::new();
    for line in 0..lines {
        writeln!(
            source,
            "export function handler{line}(order) {{ return order.total * {line}; }}"
        )
        .unwrap();
    }
    let mappings = format!("AAAA{}", ";AACA".repeat(lines - 1));
    let map = serde_json::to_vec(&json!({
        "version": 3,
        "file": "big.js",
        "sources": ["../../resources/js/big.ts"],
        "sourcesContent": [source],
        "names": [],
        "mappings": mappings,
    }))
    .unwrap();
    assert!(map.len() > 5_000_000, "the map has {} bytes", map.len());
    let url = "https://shop.example.com/build/assets/big-1a2b3c4d.js";
    upload(&app, "shop@3.0.0", "~/build/assets/big-1a2b3c4d.js", None, &map).await;
    let events: Vec<Value> = (0..100_u64)
        .map(|index| {
            let mut event = browser_event(&uuid::Uuid::new_v4().to_string(), "shop@3.0.0", url);
            event["data"]["exceptions"][0]["frames"] =
                json!([{ "file": url, "abs_path": url, "line": 1000 + index * 997, "column": 1 }]);
            event
        })
        .collect();
    send_batch(&app, &events).await;

    let started = Instant::now();
    assert_eq!(app.process().await, 100);
    let elapsed = started.elapsed();

    eprintln!(
        "one batch of 100 events with a map of {} bytes: {} ms",
        map.len(),
        elapsed.as_millis()
    );
    assert!(elapsed.as_secs() < 60, "the batch took {elapsed:?}");
    let mapped = app
        .count("SELECT COUNT(*) FROM events WHERE platform = 'javascript'")
        .await;
    assert_eq!(mapped, 100);
    let payload = app
        .payload(
            &app.text("SELECT CAST(event_id AS TEXT) FROM events ORDER BY id LIMIT 1")
                .await
                .unwrap(),
        )
        .await;
    assert_eq!(top_frame(&payload)["filename"], "resources/js/big.ts");
    assert_eq!(top_frame(&payload)["lineno"], 1000);
}
