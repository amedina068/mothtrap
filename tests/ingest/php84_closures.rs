//! PHP 8.4 and later put the place of a closure into its name, for example
//! `{closure:Illuminate\Pipeline\Pipeline::carry():194}` or `{closure:/srv/app/routes/web.php:13}`.
//! From the v0.3.3 dogfood report of 2026-12-15 (N1 and N2):
//!
//! - N1: the fingerprint reads each `{closure:…}` as `{closure}`. A vendor line, a deploy folder
//!   or a move from PHP 8.3 does not make a new issue. An issue that v0.3.3 stored with the old
//!   fingerprint gets the next event of the same frames, and it takes the new fingerprint.
//! - N2: the culprit shows the path of a file closure relative to `server.root`.

use crate::ingest_support::{ROLLBAR_SERVER, SENTRY_KEY, TestApp, envelope, new_id, post_with};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The fingerprint that v0.3.3 wrote for `vendor_closure_item(194)`. The upgrade tests store an
/// issue with it, as a v0.3.3 database has it.
const V0_3_3_FINGERPRINT: &str = "50abbc824b594620ed8d2827bdb962e90fbd663a9d7d840ea7eedfb313e52690";

/// A rollbar-php item. The frames go from the oldest to the newest, and each `method` is the
/// function that the line calls, as rollbar-php sends it.
fn item(root: &str, class: &str, middle_method: &str) -> Vec<u8> {
    let item = json!({
        "access_token": ROLLBAR_SERVER,
        "data": {
            "environment": "production",
            "level": "error",
            "uuid": uuid::Uuid::new_v4().to_string(),
            "language": "php",
            "notifier": {"name": "rollbar-php", "version": "4.2.1"},
            "server": {"root": root, "host": "web-1"},
            "body": {"trace": {
                "exception": {"class": class, "message": "closure test"},
                "frames": [
                    {"filename": format!("{root}/public/index.php"), "lineno": 20,
                     "method": "Illuminate\\Foundation\\Http\\Kernel::handle"},
                    {"filename": format!("{root}/app/Http/Middleware/Auth.php"), "lineno": 28,
                     "method": middle_method},
                    {"filename": format!("{root}/app/Svc.php"), "lineno": 9}
                ]
            }}
        }
    });
    serde_json::to_vec(&item).expect("json")
}

/// The Laravel pipeline closure of PHP 8.4, at a vendor line.
fn vendor_closure_item(line: u32) -> Vec<u8> {
    item(
        "/srv/app",
        "PipelineError",
        &format!(
            "Illuminate\\Pipeline\\Pipeline::{{closure:{{closure:Illuminate\\Pipeline\\Pipeline::carry():{line}}}:{}}}",
            line + 1
        ),
    )
}

/// A file closure of PHP 8.4 in a release folder.
fn release_closure_item(release: &str) -> Vec<u8> {
    let root = format!("/srv/app/releases/{release}");
    item(&root, "DeployError", &format!("{{closure:{root}/app/Svc.php:9}}"))
}

async fn send_item(app: &TestApp, body: Vec<u8>) {
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-rollbar-access-token", ROLLBAR_SERVER),
            ],
            body,
        ))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
}

async fn new_issue_signals(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue'")
        .await
}

#[laravel::test]
async fn a_vendor_closure_line_does_not_split_the_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send_item(&app, vendor_closure_item(194)).await;
    send_item(&app, vendor_closure_item(201)).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    assert_eq!(new_issue_signals(&app).await, 1);
}

#[laravel::test]
async fn a_new_release_folder_does_not_split_the_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send_item(&app, release_closure_item("20261201")).await;
    send_item(&app, release_closure_item("20261215")).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
}

#[laravel::test]
async fn php_8_3_and_php_8_4_closure_names_are_one_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send_item(
        &app,
        item("/srv/app", "PipelineError", "Illuminate\\Pipeline\\Pipeline::{closure}"),
    )
    .await;
    send_item(&app, vendor_closure_item(194)).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
}

/// sentry-php also sends the PHP 8.4 names.
#[laravel::test]
async fn a_sentry_php_closure_line_does_not_split_the_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    for line in [194, 201] {
        let event = json!({
            "event_id": new_id(),
            "platform": "php",
            "level": "error",
            "exception": {"values": [{
                "type": "PipelineError",
                "value": "closure test",
                "stacktrace": {"frames": [
                    {"filename": "app/Http/Middleware/Auth.php", "abs_path": "/srv/app/app/Http/Middleware/Auth.php",
                     "function": format!("Illuminate\\Pipeline\\Pipeline::{{closure:Illuminate\\Pipeline\\Pipeline::carry():{line}}}"),
                     "lineno": 28, "in_app": true}
                ]}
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
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
}

/// A file closure shows its path relative to `server.root`. `abs_path` keeps the full path.
#[laravel::test]
async fn the_culprit_of_a_file_closure_has_no_server_path(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send_item(
        &app,
        item(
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

/// Stores the issue of `vendor_closure_item(194)` as v0.3.3 wrote it.
async fn store_v0_3_3_issue(app: &TestApp, id: i64, fingerprint: &str) {
    let at = "'2026-12-10 10:00:00'";
    app.exec(&format!(
        "INSERT INTO issues (id, project_id, fingerprint, grouping_version, title, culprit, level, status, \
         first_seen, last_seen, times_seen, created_at, updated_at) \
         VALUES ({id}, 1, '{fingerprint}', 1, 'PipelineError: closure test', 'x', 'error', 'unresolved', \
         {at}, {at}, 1, {at}, {at})"
    ))
    .await;
}

/// The upgrade from v0.3.3: the next event of the same frames joins the issue of the old
/// fingerprint, with no new-issue signal, and the issue takes the new fingerprint. After that, a
/// change of the vendor line also joins it.
#[laravel::test]
async fn an_issue_of_v0_3_3_gets_the_next_event_and_the_new_fingerprint(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    store_v0_3_3_issue(&app, 7, V0_3_3_FINGERPRINT).await;

    send_item(&app, vendor_closure_item(194)).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues WHERE id = 7").await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM events WHERE issue_id = 7").await, 1);
    assert_eq!(new_issue_signals(&app).await, 0);
    let fingerprint = app
        .text("SELECT fingerprint FROM issues WHERE id = 7")
        .await
        .expect("the fingerprint");
    assert_ne!(fingerprint, V0_3_3_FINGERPRINT);

    // A new vendor line finds the issue by the new fingerprint.
    send_item(&app, vendor_closure_item(201)).await;
    assert_eq!(app.process().await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues WHERE id = 7").await, 3);
    assert_eq!(new_issue_signals(&app).await, 0);
}

/// When an issue has the new fingerprint already, the event joins it. The issue of the old
/// fingerprint stays as it is, so the unique key of the fingerprint holds.
#[laravel::test]
async fn the_issue_of_the_new_fingerprint_wins_over_the_old_one(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    store_v0_3_3_issue(&app, 7, V0_3_3_FINGERPRINT).await;
    // An issue that v0.3.4 made from PHP 8.3 names, with the new fingerprint.
    send_item(
        &app,
        item("/srv/app", "PipelineError", "Illuminate\\Pipeline\\Pipeline::{closure}"),
    )
    .await;
    assert_eq!(app.process().await, 1);
    let new_id = app.count("SELECT id FROM issues WHERE id <> 7").await;

    send_item(&app, vendor_closure_item(194)).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id = {new_id}"))
            .await,
        2
    );
    assert_eq!(app.count("SELECT times_seen FROM issues WHERE id = 7").await, 1);
    assert_eq!(
        app.text("SELECT fingerprint FROM issues WHERE id = 7").await.as_deref(),
        Some(V0_3_3_FINGERPRINT)
    );
}

/// A sentry-php event with a PHP 8.4 closure name only in a vendor frame. The fingerprint of v0.3.3
/// is the same, but its secondary hash is not.
fn vendor_frame_event() -> Value {
    json!({
        "event_id": new_id(),
        "platform": "php",
        "level": "error",
        "exception": {"values": [{
            "type": "PipelineError",
            "value": "closure test",
            "stacktrace": {"frames": [
                {"filename": "vendor/laravel/Pipeline.php", "abs_path": "/srv/app/vendor/laravel/Pipeline.php",
                 "function": "Illuminate\\Pipeline\\Pipeline::{closure:Illuminate\\Pipeline\\Pipeline::carry():194}",
                 "lineno": 194, "in_app": false},
                {"filename": "app/Http/Middleware/Auth.php", "abs_path": "/srv/app/app/Http/Middleware/Auth.php",
                 "function": "App\\Http\\Middleware\\Auth::handle", "lineno": 28, "in_app": true}
            ]}
        }]}
    })
}

async fn send_envelope(app: &TestApp, event: &Value) {
    let header = json!({"event_id": event["event_id"]});
    let answer = app
        .send(post_with(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            &[("content-type", "application/x-sentry-envelope")],
            envelope(&header, event),
        ))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
}

/// The fingerprint finds the issue of v0.3.3, and the issue takes the new secondary hash.
#[laravel::test]
async fn an_issue_of_v0_3_3_takes_the_new_secondary_hash(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let event = vendor_frame_event();
    let received = ingest_core::normalize::Received {
        event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
        received_at: ingest_core::time::parse_text("2026-12-11T10:00:01Z").expect("a time"),
        client_ip: None,
        endpoint: ingest_core::model::Endpoint::Envelope,
    };
    let grouping = ingest_core::grouping::group(
        &ingest_core::normalize::sentry::normalize(&event, &received).expect("a Sentry event"),
    );
    let legacy = grouping.legacy.expect("the secondary hash of v0.3.3 is different");
    let (old, new) = (
        legacy.secondary_hash.expect("an old secondary hash"),
        grouping.secondary_hash.expect("a new secondary hash"),
    );

    send_envelope(&app, &event).await;
    assert_eq!(app.process().await, 1);
    // The issue as v0.3.3 stored it.
    app.exec(&format!("UPDATE issues SET secondary_hash = '{old}'")).await;

    send_envelope(&app, &vendor_frame_event()).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    assert_eq!(
        app.text("SELECT secondary_hash FROM issues").await.as_deref(),
        Some(new.as_str())
    );
}
