//! The storms: one issue that loops, and the events that the ingest loses.

use app::ingest::store::schema::EXPECTED_MIGRATION;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::ingest_support::*;

/// `count` events of one loop. Each one has its own id, message and user, as real events have.
fn a_loop(count: usize) -> Vec<Value> {
    (0..count)
        .map(|number| {
            let mut event = error_event(&new_id(), "LoopError", "poll", 12);
            event["user"]["id"] = json!(number.to_string());
            event["exceptions"][0]["message"] = json!(format!("Job {number} of {} failed", new_id()));
            event
        })
        .collect()
}

fn rare(number: usize) -> Value {
    error_event(&new_id(), "RareError", &format!("rare_{number}"), 1)
}

async fn accepted(app: &TestApp, events: &[Value]) -> i64 {
    let answer = app.send(batch_request(INGEST_KEY, events)).await;
    answer.json["accepted"].as_i64().unwrap_or(0)
}

async fn set_issue_limit(app: &TestApp, limit: Option<i64>) {
    let limit = limit.map_or_else(|| "NULL".to_owned(), |limit| limit.to_string());
    app.exec(&format!(
        "UPDATE projects SET issue_limit_per_minute = {limit}, updated_at = '2026-12-11 09:30:00' WHERE id = 1"
    ))
    .await;
    app.reload().await;
}

/// `times_seen`, `times_sampled` and the stored events of the loop.
async fn loop_counts(app: &TestApp) -> (i64, i64, i64) {
    let of = async |column: &str| {
        app.count(&format!(
            "SELECT COALESCE(SUM({column}), 0) FROM issues WHERE title LIKE 'LoopError%'"
        ))
        .await
    };
    let stored = app
        .count("SELECT COUNT(*) FROM events e JOIN issues i ON i.id = e.issue_id WHERE i.title LIKE 'LoopError%'")
        .await;
    (of("times_seen").await, of("times_sampled").await, stored)
}

/// The acceptance test of the limit for each issue.
#[laravel::test]
async fn rare_errors_come_in_while_a_loop_runs(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let mut rare_accepted = 0;

    // 3,000 events of one loop in one minute, with the default limit of 1,000 events. A rare error
    // comes after each 100 events.
    for number in 0..30 {
        assert_eq!(accepted(&app, &a_loop(100)).await, 100);
        rare_accepted += accepted(&app, &[rare(number)]).await;
    }
    app.process().await;

    assert_eq!(rare_accepted, 30);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issues WHERE title LIKE 'RareError%'")
            .await,
        30
    );
    // Each event of the loop counts, and only the first 100 have their details.
    assert_eq!(loop_counts(&app).await, (3000, 2900, 100));
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 31);
    assert_eq!(
        app.count("SELECT SUM(count) FROM issue_hourly_counts").await,
        3030,
        "the charts count each event"
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM project_event_losses").await, 0);
}

#[laravel::test]
async fn the_limit_of_an_issue_starts_again_each_minute_and_can_be_off(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;

    accepted(&app, &a_loop(20)).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (20, 15, 5));

    app.set_time("2026-12-11T10:01:00Z");
    accepted(&app, &a_loop(20)).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (40, 30, 10));
    assert_eq!(
        app.text("SELECT CAST(last_seen AS TEXT) FROM issues").await.as_deref(),
        Some("2026-12-11 10:01:00")
    );

    set_issue_limit(&app, None).await;
    accepted(&app, &a_loop(20)).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (60, 30, 30));
}

/// The door does not see that two stack traces are one issue. The worker does.
#[laravel::test]
async fn the_events_of_one_issue_with_other_lines_share_one_limit(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;

    let events: Vec<Value> = (0..12)
        .map(|line| error_event(&new_id(), "LoopError", "poll", line))
        .collect();
    accepted(&app, &events).await;
    app.process().await;

    assert_eq!(loop_counts(&app).await, (12, 7, 5));
}

#[laravel::test]
async fn an_event_that_changes_the_issue_is_always_stored(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(1)).await;
    let stored = async |app: &TestApp, id: &str| {
        app.count(&format!(
            "SELECT COUNT(*) FROM events WHERE CAST(event_id AS TEXT) = '{id}'"
        ))
        .await
            == 1
    };

    accepted(&app, &a_loop(3)).await;
    app.process().await;

    // The event that raises the level.
    let worse = new_id();
    let mut event = error_event(&worse, "LoopError", "poll", 12);
    event["level"] = json!("fatal");
    accepted(&app, &[event]).await;
    app.process().await;
    assert!(stored(&app, &worse).await);

    // The event that opens a resolved issue again.
    app.exec("UPDATE issues SET status = 'resolved', resolved_at = '2026-12-11 10:00:00'")
        .await;
    let back = new_id();
    let mut event = error_event(&back, "LoopError", "poll", 99);
    event["level"] = json!("fatal");
    accepted(&app, &[event]).await;
    app.process().await;
    assert!(stored(&app, &back).await);

    assert_eq!(loop_counts(&app).await, (5, 2, 3));
}

#[laravel::test]
async fn a_threshold_rule_counts_the_events_with_no_details(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(10)).await;
    app.exec(
        "INSERT INTO alert_rules (project_id, name, \"trigger\", threshold_count, threshold_window_minutes, \
         environment, cooldown_minutes, is_active, created_at, updated_at) VALUES \
         (1, 'Spike', 'threshold', 250, 5, 'production', 60, true, '2026-12-11 09:00:00', '2026-12-11 09:00:00')",
    )
    .await;
    app.reload().await;
    let signals = "SELECT COUNT(*) FROM issue_signals WHERE kind = 'threshold'";

    accepted(&app, &a_loop(100)).await;
    app.process().await;
    app.set_time("2026-12-11T10:01:00Z");
    accepted(&app, &a_loop(100)).await;
    app.process().await;
    assert_eq!(app.count(signals).await, 0);

    accepted(&app, &a_loop(100)).await;
    app.process().await;
    assert_eq!(app.count(signals).await, 1);
    // The alert links to an event with its details.
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM issue_signals s JOIN events e ON e.event_id = s.event_id WHERE s.kind = 'threshold'"
        )
        .await,
        1
    );
    let (seen, sampled, events) = loop_counts(&app).await;
    assert_eq!((seen, sampled + events), (300, 300));
}

#[laravel::test]
async fn the_held_counts_stay_when_the_server_stops_and_starts(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    accepted(&app, &a_loop(50)).await;

    // The last run of the tick at a shutdown puts the counts into the spool.
    app.ingest.flush_counts().await;
    let mut app = app.restart().await;
    app.process().await;

    assert_eq!(loop_counts(&app).await, (50, 45, 5));
}

/// The reasons with their counts of project 1 for one hour.
async fn losses(app: &TestApp, hour: &str) -> Vec<(&'static str, i64)> {
    let mut rows = Vec::new();
    for reason in [
        "address_limit",
        "invalid",
        "key_limit",
        "not_stored",
        "project_limit",
        "server_busy",
        "too_large",
    ] {
        let count = app
            .count(&format!(
                "SELECT COALESCE(SUM(count), 0) FROM project_event_losses \
                 WHERE project_id = 1 AND hour = '{hour}' AND reason = '{reason}'"
            ))
            .await;
        if count > 0 {
            rows.push((reason, count));
        }
    }
    rows
}

#[laravel::test]
async fn the_refused_events_count_for_each_hour_and_reason(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.exec("UPDATE projects SET rate_limit_per_minute = 5, updated_at = '2026-12-11 09:30:00' WHERE id = 1")
        .await;
    app.reload().await;
    let events: Vec<Value> = (0..8).map(rare).collect();

    // Five events fit, and three are refused in the answer. Then the bucket is empty: the server
    // does not read the body, so each request counts as one event.
    assert_eq!(accepted(&app, &events).await, 5);
    for _ in 0..4 {
        let answer = app.send(batch_request(INGEST_KEY, &events)).await;
        assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    }
    app.process().await;
    assert_eq!(losses(&app, "2026-12-11 10:00:00").await, [("project_limit", 7)]);
    assert_eq!(app.count("SELECT COUNT(*) FROM project_event_losses").await, 1);

    // The key has its own limit, and the next hour has its own row.
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 2, updated_at = '2026-12-11 09:40:00' WHERE id = 1")
        .await;
    app.reload().await;
    app.set_time("2026-12-11T11:00:00Z");
    assert_eq!(accepted(&app, &events).await, 2);
    app.process().await;
    assert_eq!(losses(&app, "2026-12-11 11:00:00").await, [("key_limit", 6)]);
}

#[laravel::test]
async fn an_event_that_the_server_cannot_read_counts_as_lost(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let send = async |app: &TestApp, body: String| {
        app.send(post_with(
            BATCH_URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &format!("Bearer {INGEST_KEY}")),
            ],
            body,
        ))
        .await
    };

    send(&app, "not json".to_owned()).await;
    let large = json!({ "extra": { "a": "x".repeat(1_100_000) } });
    send(
        &app,
        json!({ "items": [
            { "type": "event", "data": large },
            { "type": "event", "id": "not a uuid", "data": {} },
            { "type": "event", "data": { "message": "ok" } },
            // Not an event, so not a lost event.
            { "type": "check_in", "data": {} },
        ]})
        .to_string(),
    )
    .await;
    app.process().await;

    assert_eq!(
        losses(&app, "2026-12-11 10:00:00").await,
        [("invalid", 2), ("too_large", 1)]
    );
}

#[laravel::test]
async fn the_loss_of_a_deleted_project_does_not_stop_the_other_projects(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.exec("UPDATE projects SET rate_limit_per_minute = 1, updated_at = '2026-12-11 09:30:00'")
        .await;
    app.reload().await;
    for key in [INGEST_KEY, OTHER_PROJECT_KEY] {
        app.send(batch_request(key, &[rare(1), rare(2)])).await;
    }
    app.exec("DELETE FROM projects WHERE id = 2").await;
    app.process().await;

    assert_eq!(losses(&app, "2026-12-11 10:00:00").await, [("project_limit", 1)]);
}

#[test]
fn the_worker_waits_for_the_last_migration_of_its_tables() {
    assert_eq!(
        EXPECTED_MIGRATION,
        "2026_12_23_000300_create_project_event_losses_table"
    );
}

/// An SDK sends a stored event again, and the event is the first repeat that the server holds.
#[laravel::test]
async fn a_duplicate_at_the_start_of_the_repeats_does_not_lose_their_count(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        set_issue_limit(&app, Some(5)).await;
        let events = a_loop(5);
        assert_eq!(accepted(&app, &events).await, 5);
        app.process().await;

        let mut again = vec![events[4].clone()];
        again.extend(a_loop(9));
        assert_eq!(accepted(&app, &again).await, 10);
        app.process().await;

        let (seen, sampled, stored) = loop_counts(&app).await;
        assert_eq!(stored, 5);
        // The duplicate counts one more time: the record holds only a count.
        assert_eq!((seen, sampled), (15, 9));
    }
}
