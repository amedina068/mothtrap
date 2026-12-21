//! PHP 8.4 and later put the place of a closure into its name, for example
//! `{closure:Illuminate\Pipeline\Pipeline::carry():194}` or `{closure:/srv/app/routes/web.php:13}`.
//! From the v0.3.3 dogfood report of 2026-12-15 (N1 and N2):
//!
//! - N1: the fingerprint reads each `{closure:…}` as `{closure}`. A vendor line, a deploy folder
//!   or a move from PHP 8.3 does not make a new issue.
//! - N2: the culprit shows the path of a file closure relative to the project folder.

use crate::ingest_support::{TestApp, new_id, send_event};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A PHP event of the protocol v1. The frames go from the newest to the oldest, and each frame has
/// the function that holds its line. `function` is the function of the newest frame.
fn php_event(root: &str, class: &str, function: &str) -> Value {
    json!({
        "event_id": new_id(),
        "platform": "php",
        "level": "error",
        "environment": "production",
        "exceptions": [{
            "type": class,
            "message": "closure test",
            "frames": [
                {"file": "app/Svc.php", "abs_path": format!("{root}/app/Svc.php"), "line": 9,
                 "function": function},
                {"file": "app/Http/Middleware/Auth.php", "abs_path": format!("{root}/app/Http/Middleware/Auth.php"),
                 "line": 28, "function": "App\\Http\\Middleware\\Auth::handle"},
                {"file": "public/index.php", "abs_path": format!("{root}/public/index.php"), "line": 20}
            ]
        }]
    })
}

/// The Laravel pipeline closure of PHP 8.4, at a vendor line.
fn vendor_closure_event(line: u32) -> Value {
    php_event(
        "/srv/app",
        "PipelineError",
        &format!(
            "Illuminate\\Pipeline\\Pipeline::{{closure:{{closure:Illuminate\\Pipeline\\Pipeline::carry():{line}}}:{}}}",
            line + 1
        ),
    )
}

/// A file closure of PHP 8.4 in a release folder.
fn release_closure_event(release: &str) -> Value {
    let root = format!("/srv/app/releases/{release}");
    php_event(&root, "DeployError", &format!("{{closure:{root}/app/Svc.php:9}}"))
}

async fn send(app: &TestApp, event: &Value) {
    let answer = send_event(app, event).await;
    assert_eq!(answer.status, 202, "{}", answer.text);
}

async fn new_issue_signals(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue'")
        .await
}

#[laravel::test]
async fn a_vendor_closure_line_does_not_split_the_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&app, &vendor_closure_event(194)).await;
    send(&app, &vendor_closure_event(201)).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    assert_eq!(new_issue_signals(&app).await, 1);
}

#[laravel::test]
async fn a_new_release_folder_does_not_split_the_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&app, &release_closure_event("20261201")).await;
    send(&app, &release_closure_event("20261215")).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
}

#[laravel::test]
async fn php_8_3_and_php_8_4_closure_names_are_one_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(
        &app,
        &php_event("/srv/app", "PipelineError", "Illuminate\\Pipeline\\Pipeline::{closure}"),
    )
    .await;
    send(&app, &vendor_closure_event(194)).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
}

/// A file closure shows its path relative to the project folder. `abs_path` keeps the full path.
#[laravel::test]
async fn the_culprit_of_a_file_closure_has_no_server_path(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(
        &app,
        &php_event(
            "/srv/app",
            "RouteError",
            "Illuminate\\Routing\\RouteFileRegistrar::{closure:{closure:/srv/app/routes/web.php:13}:21}",
        ),
    )
    .await;
    app.process().await;

    assert_eq!(
        app.text("SELECT culprit FROM issues").await.as_deref(),
        Some("Illuminate\\Routing\\RouteFileRegistrar::{closure:{closure:routes/web.php:13}:21}")
    );
    let event_id = app
        .text("SELECT CAST(event_id AS TEXT) FROM events")
        .await
        .expect("one event");
    let payload: Value = app.payload(&event_id).await;
    assert_eq!(
        payload["exception"]["values"][0]["stacktrace"]["frames"][2]["abs_path"],
        "/srv/app/app/Svc.php"
    );
}
