//! The grouping bridge of the migration window (`docs/ingest-v1.md`, section 14). An app moves
//! from rollbar-laravel or sentry-laravel to rustybar-laravel. The same error must land in the
//! same issue, in both directions, with no new-issue signal.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the test helpers stop the test on the first failure"
)]

use crate::ingest_support::{ROLLBAR_SERVER, SENTRY_KEY, TestApp, envelope, new_id, post_with};
use app::actions::project_keys::digest;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The server key of project 1. The database keeps only its digest.
const SERVER_KEY: &str = "rbs_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b";

const ROOT: &str = "/var/www/shop";

/// One frame: the path relative to `ROOT`, the line, and the function that holds the line.
type TraceFrame = (&'static str, u64, Option<&'static str>);

/// The trace of `docs/ingest-v1.md`, section 14, oldest first.
const CHECKOUT: [TraceFrame; 4] = [
    ("public/index.php", 51, None),
    (
        "vendor/laravel/framework/src/Illuminate/Routing/ControllerDispatcher.php",
        46,
        Some("Illuminate\\Routing\\ControllerDispatcher::dispatch"),
    ),
    (
        "app/Http/Controllers/CheckoutController.php",
        30,
        Some("App\\Http\\Controllers\\CheckoutController::store"),
    ),
    ("app/Services/Payments.php", 44, Some("App\\Services\\Payments::charge")),
];

/// Adds the server key of project 1 and loads the key cache.
async fn with_key(laravel: &Application) -> TestApp {
    let app = TestApp::new(laravel).await;
    let at = "'2026-12-11 09:00:00'";
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) \
         VALUES (1, 'Server key', 'rustybar', '{}', 'server', true, {at}, {at})",
        digest(SERVER_KEY).unwrap().as_str(),
    ))
    .await;
    app.reload().await;
    app
}

/// A rollbar-laravel item of the checkout error. rollbar-php names each frame with the function
/// that its line calls, so the frame of the throw has no `method`.
fn rollbar_item(fingerprint: Option<&str>) -> Value {
    let frames: Vec<Value> = CHECKOUT
        .iter()
        .enumerate()
        .map(|(index, (path, line, _))| {
            let called = CHECKOUT.get(index + 1).and_then(|newer| newer.2);
            json!({"filename": format!("{ROOT}/{path}"), "lineno": line, "method": called})
        })
        .collect();
    let mut data = json!({
        "environment": "production",
        "level": "error",
        "uuid": uuid::Uuid::new_v4().to_string(),
        "language": "php",
        "notifier": {"name": "rollbar-php", "version": "4.2.1"},
        "server": {"root": ROOT, "host": "web-1"},
        "body": {"trace": {
            "exception": {"class": "RuntimeException", "message": "Card declined"},
            "frames": frames
        }}
    });
    if let Some(fingerprint) = fingerprint {
        data["fingerprint"] = json!(fingerprint);
    }
    json!({"access_token": ROLLBAR_SERVER, "data": data})
}

/// The v1 frames of the checkout error, newest first.
fn v1_frames() -> Vec<Value> {
    CHECKOUT
        .iter()
        .rev()
        .map(|(path, line, function)| {
            json!({"function": function, "file": path, "abs_path": format!("{ROOT}/{path}"), "line": line})
        })
        .collect()
}

/// A rustybar-laravel event of the checkout error.
fn v1_event(fingerprint: Option<&[&str]>) -> Value {
    let mut data = json!({
        "level": "error",
        "platform": "php",
        "environment": "production",
        "exceptions": [{
            "type": "RuntimeException",
            "message": "Card declined",
            "mechanism": {"type": "laravel.exception_handler", "handled": false},
            "frames": v1_frames()
        }]
    });
    if let Some(fingerprint) = fingerprint {
        data["fingerprint"] = json!(fingerprint);
    }
    data
}

async fn send_rollbar(app: &TestApp, item: &Value) {
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-rollbar-access-token", ROLLBAR_SERVER),
            ],
            serde_json::to_vec(item).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
}

async fn send_v1(app: &TestApp, data: Value) {
    let batch = json!({
        "sent_at": "2026-12-11T09:59:59.900Z",
        "sdk": {"name": "rustybar.php.laravel", "version": "0.1.0"},
        "items": [{"type": "event", "id": new_id(), "data": data}]
    });
    let answer = app
        .send(post_with(
            "/api/ingest/v1/batch",
            &[
                ("content-type", "application/json"),
                ("authorization", &format!("Bearer {SERVER_KEY}")),
            ],
            serde_json::to_vec(&batch).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, 202, "{}", answer.text);
}

async fn send_sentry(app: &TestApp) {
    let frames: Vec<Value> = CHECKOUT
        .iter()
        .map(|(path, line, function)| {
            json!({"function": function, "filename": path, "abs_path": format!("{ROOT}/{path}"), "lineno": line})
        })
        .collect();
    let event = json!({
        "event_id": new_id(),
        "platform": "php",
        "level": "error",
        "environment": "production",
        "sdk": {"name": "sentry.php.laravel", "version": "4.10.0"},
        "exception": {"values": [{
            "type": "RuntimeException",
            "value": "Card declined",
            "stacktrace": {"frames": frames}
        }]}
    });
    let header = json!({"event_id": event["event_id"]});
    let answer = app
        .send(post_with(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            &[("content-type", "application/x-sentry-envelope")],
            envelope(&header, &event),
        ))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
}

async fn new_issue_signals(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue'")
        .await
}

async fn fingerprint(app: &TestApp) -> String {
    app.text("SELECT fingerprint FROM issues").await.expect("one issue")
}

/// Checks that the project has one issue with all the events.
async fn assert_one_issue(app: &TestApp, events: i64) {
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, events);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, events);
    assert_eq!(new_issue_signals(app).await, 1);
}

/// The first rustybar-laravel event joins the rollbar-laravel issue, and the issue takes the v1
/// fingerprint. A rollbar-laravel event after that (an old server in a rolling deploy) finds the
/// issue by the bridge in the other direction, and the issue keeps the v1 fingerprint.
#[laravel::test]
async fn a_rollbar_php_issue_gets_the_rustybar_php_event_of_the_same_error(laravel: Application) {
    let mut app = with_key(&laravel).await;
    send_rollbar(&app, &rollbar_item(None)).await;
    assert_eq!(app.process().await, 1);
    let old = fingerprint(&app).await;

    send_v1(&app, v1_event(None)).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 2).await;
    let new = fingerprint(&app).await;
    assert_ne!(new, old);

    send_rollbar(&app, &rollbar_item(None)).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 3).await;
    assert_eq!(fingerprint(&app).await, new);

    send_v1(&app, v1_event(None)).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 4).await;
}

/// The reverse order: the rustybar-laravel event makes the issue, and the rollbar-laravel event
/// joins it. The issue keeps the v1 fingerprint.
#[laravel::test]
async fn a_rustybar_php_issue_gets_the_rollbar_php_event_of_the_same_error(laravel: Application) {
    let mut app = with_key(&laravel).await;
    send_v1(&app, v1_event(None)).await;
    assert_eq!(app.process().await, 1);
    let new = fingerprint(&app).await;

    send_rollbar(&app, &rollbar_item(None)).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 2).await;
    assert_eq!(fingerprint(&app).await, new);
}

/// sentry-php names the frames as the rustybar SDKs do. The fingerprint is the same, with no
/// bridge.
#[laravel::test]
async fn a_sentry_laravel_issue_gets_the_rustybar_php_event_of_the_same_error(laravel: Application) {
    let mut app = with_key(&laravel).await;
    send_sentry(&app).await;
    assert_eq!(app.process().await, 1);
    let sentry = fingerprint(&app).await;

    send_v1(&app, v1_event(None)).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 2).await;
    assert_eq!(fingerprint(&app).await, sentry);
}

/// rollbar-laravel hashes the formatted message. rustybar-laravel also sends the template, and the
/// hash reads the template first. The bridge hash of the formatted text finds the old issue.
#[laravel::test]
async fn a_rollbar_php_message_issue_gets_the_rustybar_php_message(laravel: Application) {
    let mut app = with_key(&laravel).await;
    let item = json!({
        "access_token": ROLLBAR_SERVER,
        "data": {
            "environment": "production",
            "level": "warning",
            "uuid": uuid::Uuid::new_v4().to_string(),
            "language": "php",
            "notifier": {"name": "rollbar-php", "version": "4.2.1"},
            "body": {"message": {"body": "Payment gateway slow: 1200 ms"}}
        }
    });
    send_rollbar(&app, &item).await;
    assert_eq!(app.process().await, 1);
    let old = fingerprint(&app).await;

    send_v1(
        &app,
        json!({
            "level": "warning",
            "platform": "php",
            "environment": "production",
            "message": {"formatted": "Payment gateway slow: 950 ms", "template": "Payment gateway slow: {duration} ms"}
        }),
    )
    .await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 2).await;
    assert_ne!(fingerprint(&app).await, old);
}

/// The same custom fingerprint gives the same hash in both SDKs. A custom fingerprint never
/// bridges: a v1 event with one does not join the issue of the default hash.
#[laravel::test]
async fn a_custom_fingerprint_never_bridges(laravel: Application) {
    let mut app = with_key(&laravel).await;
    send_rollbar(&app, &rollbar_item(Some("checkout-declined"))).await;
    assert_eq!(app.process().await, 1);
    send_v1(&app, v1_event(Some(&["checkout-declined"]))).await;
    assert_eq!(app.process().await, 1);
    assert_one_issue(&app, 2).await;

    send_rollbar(&app, &rollbar_item(None)).await;
    assert_eq!(app.process().await, 1);
    send_v1(&app, v1_event(Some(&["checkout", "declined"]))).await;
    assert_eq!(app.process().await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 3);
    assert_eq!(new_issue_signals(&app).await, 3);
}

/// A Vite bundle name has a content hash that changes on each deploy. For a v1 browser event, the
/// normalizer makes the module of each frame from its URL with no hash, so a new deploy keeps the
/// issue. The browser needs no bridge.
#[laravel::test]
#[ignore = "S4: the module rule of JavaScript frames in the v1 normalizer"]
async fn a_new_bundle_hash_keeps_the_browser_issue(laravel: Application) {
    let mut app = with_key(&laravel).await;
    for hash in ["3f9c2a1b", "77aa01ff"] {
        let url = format!("https://shop.example.com/build/assets/app-{hash}.js");
        send_v1(
            &app,
            json!({
                "level": "error",
                "platform": "javascript",
                "exceptions": [{
                    "type": "TypeError",
                    "message": "Cannot read properties of undefined (reading 'total')",
                    "frames": [
                        {"function": "Ne", "file": url, "abs_path": url, "line": 1, "column": 48213},
                        {"function": "HTMLButtonElement.<anonymous>", "file": url, "abs_path": url, "line": 1, "column": 50110}
                    ]
                }]
            }),
        )
        .await;
        assert_eq!(app.process().await, 1);
    }
    assert_one_issue(&app, 2).await;
}
