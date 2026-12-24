//! The issues from before the grouping rules of today. The next event of an old error must go to its
//! old issue, and the owner must see no change (`app::ingest::store::old_issues`).

#![allow(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use crate::ingest_support::*;
use app::ingest::store;
use ingest_core::grouping::{self, Version};
use ingest_core::model::Endpoint;
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{self, Batch};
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
async fn old_issue(mut app: TestApp, event: &Value) -> (TestApp, i64) {
    send_event(&app, event).await;
    app.process().await;
    let id = app.count("SELECT MAX(id) FROM issues").await;

    let received = Received {
        event_id: new_id(),
        received_at: time(T0),
        client_ip: None,
        endpoint: Endpoint::Batch,
    };
    let batch = Batch {
        sdk: None,
        sent_at: None,
    };
    let normalized = mothtrap::normalize(event, &batch, &received).unwrap();
    let (fingerprint, secondary) = grouping::hashes(&normalized, Version::One);
    let secondary = secondary.map_or_else(|| "NULL".to_owned(), |hash| format!("'{hash}'"));
    app.exec(&format!(
        "UPDATE issues SET fingerprint = '{fingerprint}', secondary_hash = {secondary}, grouping_version = 1 WHERE id = {id}"
    ))
    .await;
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
    app.exec("UPDATE issues SET status = 'muted', title = 'The old title', times_seen = 40")
        .await;

    send_and_process(&mut app, &[again(&event), again(&event)]).await;

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    let same = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {id} AND status = 'muted' AND title = 'The old title' \
         AND times_seen = 42 AND grouping_version = 2"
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

#[laravel::test]
async fn the_first_cause_of_a_mixed_issue_keeps_it(laravel: Application) {
    let (orders, carts) = (error_in("orders/views.py"), error_in("carts/views.py"));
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
