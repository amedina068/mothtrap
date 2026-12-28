//! The source maps in the worker: the lookup by release and URL (the Mothtrap browser SDK),
//! `last_used_at`, the frames with no map, a map that does not parse, and one batch with a 5 MB
//! map.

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

pub fn fixture_map() -> Vec<u8> {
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

/// A real app with two builds (`tests/fixtures/source-maps/vite`). In the second build, a second page uses
/// `import()`, so the code of Vite moves to its own file, and that file has no map.
#[laravel::test]
async fn an_error_stays_one_issue_when_the_code_of_the_bundler_moves_to_another_file(laravel: Application) {
    let mut app = with_key(&laravel).await;
    for (release, folder, files) in [
        ("shop@1.0.0", "one", ["index-CaiVHSlR.js", "cart-DFBrzpRk.js"]),
        ("shop@2.0.0", "two", ["index-CfB-9daY.js", "cart-DFBrzpRk.js"]),
    ] {
        for file in files {
            let map = fixture(&format!("source-maps/vite/{folder}/{file}.map"));
            upload(&app, release, &format!("~/build/{file}"), None, &map).await;
        }
    }
    let event = |release: &str, message: &str, frames: [(&str, u64); 3]| {
        let id = new_id();
        let mut event = browser_event(&id, release, URL);
        event["data"]["exceptions"][0]["type"] = json!("RangeError");
        event["data"]["exceptions"][0]["message"] = json!(message);
        event["data"]["exceptions"][0]["frames"] = frames
            .iter()
            .map(|(file, column)| {
                let url = format!("https://shop.example.com/build/{file}");
                json!({ "file": url, "abs_path": url, "line": 1, "column": column })
            })
            .collect();
        (id, event)
    };
    let one = [
        ("cart-DFBrzpRk.js", 41),
        ("index-CaiVHSlR.js", 2469),
        ("index-CaiVHSlR.js", 2417),
    ];
    let two = [
        ("cart-DFBrzpRk.js", 41),
        ("index-CfB-9daY.js", 194),
        ("preload-helper-Cz78mqem.js", 2358),
    ];
    let (first, event_one) = event("shop@1.0.0", "The cart is empty", one);
    let (second, event_two) = event("shop@2.0.0", "The cart is empty", two);

    send_batch(&app, &[event_one]).await;
    assert_eq!(app.process().await, 1);
    send_batch(&app, &[event_two]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    for id in [first, second] {
        let payload = app.payload(&id).await;
        let frames = &payload["exception"]["values"][0]["stacktrace"]["frames"];
        assert_eq!(frames[0]["in_app"], false, "the code of Vite");
        assert_eq!(frames[1]["filename"], "src/main.js");
        assert_eq!(frames[2]["filename"], "src/cart.js");
    }
}

/// The stacks are from Firefox. In the build `vendor`, the map has no token before the code of Vite. The map
/// of a debug id is of exactly this file, so the code has no source. The map of a release can be of another
/// build, so the frame stays in the app.
#[laravel::test]
async fn only_the_map_of_a_debug_id_tells_that_a_position_with_no_token_has_no_source(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let cart = "cart-DFBrzpRk.js";
    let builds = [
        ("vendor", "shop-Do9BFDEo.js", "o", [2527, 2396, 2388, 2478]),
        ("grown", "grown-UME88UU5.js", "d", [2837, 2706, 2698, 2788]),
    ];
    // The two builds have the same `cart.js`, so it has the same id.
    let debug_id = |file: &str| {
        let number = [cart, builds[0].1, builds[1].1].iter().position(|name| *name == file);
        format!("4243120c-7acc-5cbc-86b7-c8a07c9c045{}", number.unwrap())
    };
    for (build, page, ..) in builds {
        for file in [page, cart] {
            let map = fixture(&format!("source-maps/vite/{build}/{file}.map"));
            upload(&app, build, &format!("~/build/{file}"), Some(&debug_id(file)), &map).await;
        }
    }
    let event = |(build, page, name, columns): (&str, &str, &str, [u64; 4]), with_id: bool| {
        let url = |file: &str| format!("https://shop.example.com/build/{file}");
        let frame = |file: &str, function: &str, column: u64| json!({ "file": url(file), "abs_path": url(file), "line": 1, "column": column, "function": function });
        let id = new_id();
        let mut event = browser_event(&id, build, URL);
        event["data"]["exceptions"][0]["frames"] = json!([
            frame(cart, "e", 41),
            frame(page, "openCart/</</<", columns[0]),
            frame(page, &format!("{name}/<"), columns[1]),
            frame(page, &format!("promise callback*{name}"), columns[2]),
            frame(page, "openCart", columns[3]),
        ]);
        if with_id {
            let image = |file: &str| json!({ "type": "sourcemap", "code_file": url(file), "debug_id": debug_id(file) });
            event["data"]["debug_meta"] = json!({ "images": [image(page), image(cart)] });
        }
        (id, event)
    };

    let (vendor, vendor_event) = event(builds[0], true);
    let (grown, grown_event) = event(builds[1], true);
    send_batch(&app, &[vendor_event, grown_event]).await;
    assert_eq!(app.process().await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    let (by_release, release_event) = event(builds[0], false);
    send_batch(&app, &[release_event]).await;
    assert_eq!(app.process().await, 1);

    for (id, helper_in_app) in [(vendor, false), (grown, false), (by_release, true)] {
        let payload = app.payload(&id).await;
        let frames = &payload["exception"]["values"][0]["stacktrace"]["frames"];
        assert_eq!(frames[4]["filename"], "src/cart.js");
        assert_eq!(frames[3]["filename"], "src/shop.js");
        assert_eq!(frames[2]["in_app"], helper_in_app);
        assert_eq!(frames[1]["in_app"], helper_in_app);
        assert_eq!(frames[0]["in_app"], true, "openCart called import()");
    }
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

const DEBUG_ID: &str = "4243120c-7acc-5cbc-86b7-c8a07c9c045b";
const SOURCE_FILE: &str = "~/build/assets/app-3f9c2a1b.js";

/// Stores a map with a debug id and no release, as the upload of a build does.
pub async fn upload_with_no_release(app: &TestApp, project: i64, content: &[u8], uploaded: &str) -> String {
    let sha256 = app::services::source_maps::sha256(content);
    let folder = app.source_map_dir().join(project.to_string());
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{sha256}.map"));
    std::fs::write(&path, content).unwrap();
    app.exec(&format!(
        "INSERT INTO source_maps (project_id, release_id, name, source_file, debug_id, sha256, size, created_at, updated_at) \
         VALUES ({project}, NULL, '{SOURCE_FILE}.map', '{SOURCE_FILE}', '{DEBUG_ID}', '{sha256}', {}, {AT}, '{uploaded}')",
        content.len()
    ))
    .await;
    path.display().to_string()
}

/// A browser event with the debug id of its file. `None` is an event with no release.
pub fn event_with_debug_id(id: &str, release: Option<&str>) -> Value {
    let mut event = browser_event(id, "any", URL);
    let data = event["data"].as_object_mut().unwrap();
    match release {
        Some(release) => data.insert("release".into(), json!(release)),
        None => data.remove("release"),
    };
    data.insert(
        "debug_meta".into(),
        json!({ "images": [{ "type": "sourcemap", "code_file": URL, "debug_id": DEBUG_ID }] }),
    );
    event
}

async fn top_function(app: &TestApp, id: &str) -> Value {
    top_frame(&app.payload(id).await)["function"].clone()
}

#[laravel::test]
async fn a_debug_id_finds_a_map_with_no_release(laravel: Application) {
    let mut app = with_key(&laravel).await;
    upload_with_no_release(&app, 1, &fixture_map(), "2026-12-11 09:00:00").await;
    let (with_release, with_none) = (new_id(), new_id());

    send_batch(
        &app,
        &[
            event_with_debug_id(&with_release, Some("shop@9.9.9")),
            event_with_debug_id(&with_none, None),
        ],
    )
    .await;
    assert_eq!(app.process().await, 2);

    assert_eq!(top_function(&app, &with_release).await, "chargeCard");
    assert_eq!(top_function(&app, &with_none).await, "chargeCard");
    let used = app
        .count("SELECT COUNT(*) FROM source_maps WHERE last_used_at IS NOT NULL")
        .await;
    assert_eq!(used, 1, "the worker writes last_used_at");
}

/// The map of another release has the same debug id, so the release of the event has no part.
#[laravel::test]
async fn a_debug_id_finds_the_map_of_another_release(laravel: Application) {
    let mut app = with_key(&laravel).await;
    upload(&app, "shop@1.0.0", SOURCE_FILE, Some(DEBUG_ID), &fixture_map()).await;
    let id = new_id();

    send_batch(&app, &[event_with_debug_id(&id, Some("shop@2.0.0"))]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(top_function(&app, &id).await, "chargeCard");
}

/// The protocol: if no map has the id, the server looks for the map of the release.
#[laravel::test]
async fn an_unknown_debug_id_uses_the_map_of_the_release(laravel: Application) {
    let mut app = with_key(&laravel).await;
    upload(&app, "shop@1.0.0", SOURCE_FILE, None, &fixture_map()).await;
    let id = new_id();

    send_batch(&app, &[event_with_debug_id(&id, Some("shop@1.0.0"))]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(top_function(&app, &id).await, "chargeCard");
}

#[laravel::test]
async fn a_debug_id_never_finds_the_map_of_another_project(laravel: Application) {
    let mut app = with_key(&laravel).await;
    app.exec(&format!(
        "INSERT INTO projects (id, organization_id, name, slug, platform, event_retention_days, created_at, updated_at) \
         SELECT 77, organization_id, 'Other', 'other-77', platform, event_retention_days, {AT}, {AT} FROM projects WHERE id = 1"
    ))
    .await;
    upload_with_no_release(&app, 77, &fixture_map(), "2026-12-11 09:00:00").await;
    let id = new_id();

    send_batch(&app, &[event_with_debug_id(&id, None)]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(top_function(&app, &id).await, "e", "the frame stays minified");
}

/// A build uploads its maps after the first visitor gets the file. The rows in memory are 30 seconds
/// old at most (`ROWS_TTL`). A restart stands for the end of that time.
#[laravel::test]
async fn a_map_that_arrives_after_the_first_event_serves_the_next_event(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let (first, second) = (new_id(), new_id());
    send_batch(&app, &[event_with_debug_id(&first, None)]).await;
    assert_eq!(app.process().await, 1);
    assert_eq!(top_function(&app, &first).await, "e");

    upload_with_no_release(&app, 1, &fixture_map(), "2026-12-11 09:00:00").await;
    let mut app = app.restart().await;
    send_batch(&app, &[event_with_debug_id(&second, None)]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(top_function(&app, &second).await, "chargeCard");
}

/// A second upload changes the row of the id and its time, so the id of the row does not tell which
/// map is the newest.
#[laravel::test]
async fn the_last_upload_of_a_debug_id_wins(laravel: Application) {
    let mut app = with_key(&laravel).await;
    upload_with_no_release(&app, 1, &fixture_map(), "2026-12-11 09:30:00").await;
    // This row has a larger id and an older time.
    let old = br#"{"version":3,"sources":["old.js"],"names":["old"],"mappings":"AAAAA"}"#;
    upload(&app, "shop@1.0.0", SOURCE_FILE, Some(DEBUG_ID), old).await;
    let id = new_id();

    send_batch(&app, &[event_with_debug_id(&id, None)]).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(top_function(&app, &id).await, "chargeCard");
}

/// The ids come from a public key. One hundred unknown ids in each event must not make one hundred
/// queries for each event.
#[laravel::test]
async fn many_unknown_debug_ids_need_few_queries(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let events: Vec<Value> = (0..20)
        .map(|_| {
            let mut event = event_with_debug_id(&new_id(), None);
            let url = |file: usize| format!("https://shop.example.com/build/{file}.js");
            event["data"]["exceptions"][0]["frames"] = (0..100)
                .map(|file| json!({ "file": url(file), "abs_path": url(file), "line": 1, "column": 1 }))
                .collect();
            event["data"]["debug_meta"]["images"] = (0..100)
                .map(|file| json!({ "type": "sourcemap", "code_file": url(file), "debug_id": new_id() }))
                .collect();
            event
        })
        .collect();
    send_batch(&app, &events).await;
    let queries = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sink = std::sync::Arc::clone(&queries);
    laravel::db::listen(move |query| {
        if query.sql.contains("source_maps") {
            sink.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    });

    assert_eq!(app.process().await, 20);

    let asked = queries.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(asked, 4, "2,000 ids, with 500 ids in each query");
}
