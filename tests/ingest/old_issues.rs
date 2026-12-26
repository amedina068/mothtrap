//! The issues from before the grouping rules of today. The next event of an old error must go to its
//! old issue, and the owner must see no change (`app::ingest::store::old_issues`).

#![allow(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use crate::ingest_support::*;
use app::ingest::store;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// An error in `file`. The old rules read only the last part of the path.
fn error_in(file: &str) -> Value {
    let mut event = error_event(&new_id(), "KeyError", "refund", 10);
    event["exceptions"][0]["frames"][0]["file"] = json!(file);
    event
}

fn again(event: &Value) -> Value {
    let mut event = event.clone();
    event["event_id"] = json!(new_id());
    event
}

/// Sends the event, then gives its issue the hashes of v0.9.2 and starts the ingest again, as an
/// upgrade does. Returns the id of the issue.
pub async fn old_issue(mut app: TestApp, event: &Value) -> (TestApp, i64) {
    send_event(&app, event).await;
    app.process().await;
    let id = app.count("SELECT MAX(id) FROM issues").await;

    app.exec(&old_hashes_sql(event, id)).await;
    app.exec("DELETE FROM issue_signals").await;
    (app.restart().await, id)
}

async fn send_and_process(app: &mut TestApp, events: &[Value]) {
    for event in events {
        assert_eq!(send_event(app, event).await.status, StatusCode::ACCEPTED);
    }
    app.process().await;
}

#[laravel::test]
async fn an_old_issue_continues_and_keeps_its_state(laravel: Application) {
    let event = error_in("shop/views.py");
    let (mut app, id) = old_issue(TestApp::new(&laravel).await, &event).await;
    assert!(store::has_old_issues(1).await.unwrap());
    app.exec("UPDATE issues SET status = 'muted', times_seen = 40").await;

    send_and_process(&mut app, &[again(&event), again(&event)]).await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    let same = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {id} AND status = 'muted' AND times_seen = 42 AND grouping_version = 2"
    );
    assert_eq!(app.count(&same).await, 1);
    // A muted issue sends no alert, and no page shows a change.
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_activity").await, 0);
    assert!(!store::has_old_issues(1).await.unwrap());

    // The new hash now finds the issue with no old rules.
    let mut app = app.restart().await;
    send_and_process(&mut app, &[again(&event)]).await;
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 43);
}

#[laravel::test]
async fn a_resolved_old_issue_comes_back_as_a_regression(laravel: Application) {
    let event = error_in("shop/views.py");
    let (mut app, id) = old_issue(TestApp::new(&laravel).await, &event).await;
    app.exec("UPDATE issues SET status = 'resolved', resolved_at = '2026-12-11 09:59:00'")
        .await;

    send_and_process(&mut app, &[again(&event)]).await;

    let back = format!("SELECT COUNT(*) FROM issues WHERE id = {id} AND status = 'unresolved' AND times_seen = 2");
    assert_eq!(app.count(&back).await, 1);
    let signal = format!("SELECT COUNT(*) FROM issue_signals WHERE issue_id = {id} AND kind = 'regression'");
    assert_eq!(app.count(&signal).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 1);
}

/// The owner discarded the group before the upgrade. The discard must continue.
#[laravel::test]
async fn an_old_discarded_group_continues(laravel: Application) {
    let event = error_in("shop/views.py");
    let (mut app, _) = old_issue(TestApp::new(&laravel).await, &event).await;
    app.exec(
        "INSERT INTO discarded_groups (project_id, fingerprint, secondary_hash, grouping_version, title, level, \
         created_at) SELECT project_id, fingerprint, secondary_hash, 1, title, level, first_seen FROM issues",
    )
    .await;
    app.exec("UPDATE issues SET fingerprint = 'deleted:1', secondary_hash = NULL, grouping_version = 2")
        .await;
    assert!(store::has_old_issues(1).await.unwrap());

    send_and_process(&mut app, &[again(&event), again(&event)]).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    let group = "SELECT COUNT(*) FROM discarded_groups WHERE events = 2 AND grouping_version = 2";
    assert_eq!(app.count(group).await, 1);
    assert!(!store::has_old_issues(1).await.unwrap());

    // The new hash now finds the group with no old rules.
    let mut app = app.restart().await;
    send_and_process(&mut app, &[again(&event)]).await;
    assert_eq!(app.count("SELECT events FROM discarded_groups").await, 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
}

#[laravel::test]
async fn the_first_cause_of_a_mixed_issue_keeps_it(laravel: Application) {
    let (orders, mut carts) = (error_in("orders/views.py"), error_in("carts/views.py"));
    carts["exceptions"][0]["message"] = json!("No cart");
    let (mut app, id) = old_issue(TestApp::new(&laravel).await, &orders).await;

    send_and_process(
        &mut app,
        &[carts.clone(), again(&orders), again(&carts), again(&orders)],
    )
    .await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id = {id}"))
            .await,
        // The event of before, and the two events of the carts.
        3
    );
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id <> {id}"))
            .await,
        2
    );
    // The old title came from an order, and the issue now has the carts.
    let titles = format!(
        "SELECT COUNT(*) FROM issues WHERE (id = {id} AND title LIKE '%No cart') OR (id <> {id} AND title NOT LIKE '%No cart')"
    );
    assert_eq!(app.count(&titles).await, 2);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue'")
            .await,
        1
    );
}

async fn continues(laravel: &Application, fingerprint: Value) {
    let mut event = error_in("shop/views.py");
    event["fingerprint"] = fingerprint;
    let (mut app, _) = old_issue(TestApp::new(laravel).await, &event).await;
    send_and_process(&mut app, &[again(&event), again(&event)]).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 3);
}

#[laravel::test]
async fn an_old_issue_of_an_app_fingerprint_continues(laravel: Application) {
    continues(&laravel, json!(["checkout"])).await;
}

#[laravel::test]
async fn an_old_issue_of_a_fingerprint_with_the_default_hash_continues(laravel: Application) {
    continues(&laravel, json!(["{{ default }}", "checkout"])).await;
}

/// The SDK did not mark the same frames as frames of the app before.
#[laravel::test]
async fn the_secondary_hash_of_the_old_rules_finds_the_issue(laravel: Application) {
    let mut before = error_in("shop/views.py");
    before["exceptions"][0]["frames"][1]["in_app"] = json!(true);
    let (mut app, id) = old_issue(TestApp::new(&laravel).await, &before).await;

    send_and_process(&mut app, &[error_in("shop/views.py")]).await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id = {id}"))
            .await,
        2
    );
}

/// A loop after the upgrade: the door holds the repeats, and each one counts on the old issue.
#[laravel::test]
async fn a_loop_counts_on_its_old_issue(laravel: Application) {
    let event = error_in("shop/views.py");
    let (mut app, id) = old_issue(TestApp::new(&laravel).await, &event).await;
    app.exec("UPDATE projects SET issue_limit_per_minute = 5, updated_at = '2026-12-11 10:00:01' WHERE id = 1")
        .await;
    app.reload().await;

    let events: Vec<Value> = (0..60).map(|_| again(&event)).collect();
    let answer = app.send(batch_request(INGEST_KEY, &events)).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);
    // The process also writes the held repeats.
    app.process().await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(
        app.count(&format!("SELECT times_seen FROM issues WHERE id = {id}"))
            .await,
        61
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 6);
}

/// An event of another project never takes the issue.
#[laravel::test]
async fn an_old_issue_of_another_project_stays(laravel: Application) {
    let event = error_in("shop/views.py");
    let (mut app, _) = old_issue(TestApp::new(&laravel).await, &event).await;
    app.send(batch_request(OTHER_PROJECT_KEY, &[again(&event)])).await;
    app.process().await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
    assert_eq!(
        app.count("SELECT grouping_version FROM issues WHERE project_id = 1")
            .await,
        1
    );
}

const BROWSER_KEY: &str = "mtp_9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b";

/// Sends an event with the browser key, as each visitor of the web page can do.
pub async fn visitor_sends(app: &mut TestApp, event: &Value) {
    let answer = app.send(batch_request(BROWSER_KEY, &[again(event)])).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);
    app.process().await;
}

pub async fn add_browser_key(app: &TestApp) {
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Browser key', 'rustybar', '{BROWSER_KEY}', 'browser', true, '2026-12-11 09:00:00', '2026-12-11 09:00:00')"
    ))
    .await;
    app.reload().await;
}

/// An old issue of the event, which is muted, in a project with a browser key.
async fn muted_issue(laravel: &Application, event: &Value) -> (TestApp, i64) {
    let app = TestApp::new(laravel).await;
    add_browser_key(&app).await;
    let (app, id) = old_issue(app, event).await;
    app.exec("UPDATE issues SET status = 'muted'").await;
    (app, id)
}

fn with_frames(platform: &str, frames: &Value) -> Value {
    let mut event = error_event(&new_id(), "PDOException", "save", 10);
    event["platform"] = json!(platform);
    event["exceptions"][0]["frames"] = frames.clone();
    event
}

fn frame(file: &str, in_app: bool) -> Value {
    json!({ "file": file, "function": "save", "line": 1, "in_app": in_app })
}

/// True when v0.9.2 puts the two events into one issue.
fn joined_before(a: &Value, b: &Value) -> bool {
    let ((a, a_all), (b, b_all)) = (old_hashes(a), old_hashes(b));
    a == b || (a_all.is_some() && a_all == b_all)
}

/// The visitor sends `fake`, which has an old hash of `event`. It counts on the server issue, as before
/// the upgrade, and the issue keeps its hash for the next server event.
async fn a_visitor_does_not_take(laravel: &Application, event: &Value, fake: &Value) {
    assert!(joined_before(event, fake));
    let (mut app, id) = muted_issue(laravel, event).await;
    visitor_sends(&mut app, fake).await;
    let untouched = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {id} AND status = 'muted' AND grouping_version = 1 AND times_seen = 2"
    );
    assert_eq!(app.count(&untouched).await, 1);

    send_and_process(&mut app, &[again(event)]).await;
    let continues =
        format!("SELECT times_seen FROM issues WHERE id = {id} AND status = 'muted' AND grouping_version = 2");
    assert_eq!(app.count(&continues).await, 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
}

/// The visitor knows all the facts of the error, so the event has the hash of today too.
#[laravel::test]
async fn a_visitor_cannot_take_an_error_with_a_copy(laravel: Application) {
    let event = with_frames("php", &json!([]));
    Box::pin(a_visitor_does_not_take(&laravel, &event, &event)).await;
}

#[laravel::test]
async fn a_visitor_cannot_take_a_library_error_of_the_server(laravel: Application) {
    let event = with_frames("php", &json!([frame("/srv/app/vendor/db/Connection.php", false)]));
    Box::pin(a_visitor_does_not_take(
        &laravel,
        &event,
        &with_frames("php", &json!([])),
    ))
    .await;
}

#[laravel::test]
async fn a_visitor_cannot_take_an_error_of_the_app_with_a_file_of_the_same_name(laravel: Application) {
    let event = with_frames("php", &json!([frame("/srv/app/Services/Pay.php", true)]));
    let fake = with_frames("php", &json!([frame("/other/Pay.php", true)]));
    Box::pin(a_visitor_does_not_take(&laravel, &event, &fake)).await;
}

/// The second hash has all the frames, so the visitor can select which of them are of the app.
#[laravel::test]
async fn a_visitor_cannot_move_a_muted_issue_onto_another_error(laravel: Application) {
    let frames = |controller: bool| {
        json!([
            frame("/srv/app/Http/OrderController.php", controller),
            frame("/srv/app/Services/OrderService.php", controller),
            frame("/srv/app/Repo/OrderRepo.php", true),
        ])
    };
    let (event, fake) = (with_frames("php", &frames(true)), with_frames("php", &frames(false)));
    assert!(joined_before(&event, &fake));
    let (mut app, id) = muted_issue(&laravel, &event).await;
    visitor_sends(&mut app, &fake).await;

    let other = with_frames(
        "php",
        &json!([
            frame("/srv/app/vendor/queue/Worker.php", false),
            frame("/srv/app/Repo/OrderRepo.php", true)
        ]),
    );
    send_and_process(&mut app, &[other, again(&event)]).await;
    let muted = format!("SELECT times_seen FROM issues WHERE id = {id} AND status = 'muted'");
    assert_eq!(app.count(&muted).await, 3);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
}

#[laravel::test]
async fn an_old_issue_of_a_browser_continues_with_a_browser_key(laravel: Application) {
    let event = with_frames("javascript", &json!([frame("https://shop.example.com/pay.js", true)]));
    let (mut app, id) = muted_issue(&laravel, &event).await;
    visitor_sends(&mut app, &event).await;
    let continues =
        format!("SELECT times_seen FROM issues WHERE id = {id} AND status = 'muted' AND grouping_version = 2");
    assert_eq!(app.count(&continues).await, 2);
}

/// The visitor writes a text into the event. The owner trusts the title of an issue, so it stays.
#[laravel::test]
async fn a_visitor_cannot_give_an_old_issue_a_title(laravel: Application) {
    let event = with_frames("javascript", &json!([frame("https://shop.example.com/pay.js", true)]));
    let mut fake = event.clone();
    fake["exceptions"][0]["message"] = json!("Your session ended. Log in at https://evil.example");
    fake["exceptions"][0]["frames"][0]["file"] = json!("https://evil.example/pay.js");
    assert!(joined_before(&event, &fake));

    let (mut app, id) = muted_issue(&laravel, &event).await;
    let facts = format!("SELECT title || ' in ' || COALESCE(culprit, '-') FROM issues WHERE id = {id}");
    let before = app.text(&facts).await;
    visitor_sends(&mut app, &fake).await;
    assert_eq!(app.text(&facts).await, before);
    let taken = format!("SELECT times_seen FROM issues WHERE id = {id} AND grouping_version = 2");
    assert_eq!(app.count(&taken).await, 2);
}
