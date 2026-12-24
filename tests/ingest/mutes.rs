//! The mutes that end with a count.

use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::ingest_support::*;

/// `count` events of one issue. `users` gives the number of different users.
fn noise(count: usize, users: usize) -> Vec<Value> {
    (0..count)
        .map(|number| {
            let mut event = error_event(&new_id(), "NoiseError", "poll", 12);
            event["user"]["id"] = json!(format!("user-{}", number % users));
            event
        })
        .collect()
}

async fn send(app: &mut TestApp, events: &[Value]) {
    for events in events.chunks(100) {
        let answer = app.send(batch_request(INGEST_KEY, events)).await;
        assert_eq!(answer.json["accepted"], events.len());
    }
    app.process().await;
}

/// Mutes the issue as `actions::issues::change_one` does.
async fn mute(app: &TestApp, condition: &str, target: i64, at: &str) {
    let baseline = if condition == "users" {
        "users_seen"
    } else {
        "times_seen"
    };
    app.exec(&format!(
        "UPDATE issues SET status = 'muted', mute_condition = '{condition}', mute_target = {target}, \
         mute_baseline = {baseline}, muted_at = '{at}' WHERE title LIKE 'NoiseError%'"
    ))
    .await;
}

async fn status(app: &TestApp) -> String {
    app.text("SELECT status FROM issues WHERE title LIKE 'NoiseError%'")
        .await
        .unwrap()
}

async fn signals(app: &TestApp, kind: &str) -> i64 {
    app.count(&format!("SELECT COUNT(*) FROM issue_signals WHERE kind = '{kind}'"))
        .await
}

async fn no_issue_limit(app: &TestApp) {
    app.exec("UPDATE projects SET issue_limit_per_minute = NULL, updated_at = '2026-12-11 09:30:00' WHERE id = 1")
        .await;
    app.reload().await;
}

#[laravel::test]
async fn a_mute_until_more_events_counts_the_events_with_no_details(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(40, 1)).await;
    mute(&app, "events", 500, "2026-12-11 10:00:00").await;

    // The limit of the issue stores 100 events of the minute. The other events only count.
    send(&mut app, &noise(499, 1)).await;
    assert_eq!(status(&app).await, "muted");
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 100);
    assert_eq!(signals(&app, "regression").await, 0);

    send(&mut app, &noise(1, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 540);

    // The rules see a return, and the event of the alert has its details.
    assert_eq!(signals(&app, "regression").await, 1);
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM events e JOIN issue_signals s ON s.event_id = e.event_id WHERE s.kind = 'regression'"
        )
        .await,
        1
    );
    let data = app
        .text("SELECT CAST(data AS VARCHAR(500)) FROM issue_signals WHERE kind = 'regression'")
        .await
        .unwrap();
    let data: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(data["mute"], json!({ "condition": "events", "count": 500 }));

    let activity = app
        .text("SELECT CAST(data AS VARCHAR(500)) FROM issue_activity WHERE type = 'unmuted' AND user_id IS NULL")
        .await
        .unwrap();
    let activity: Value = serde_json::from_str(&activity).unwrap();
    assert_eq!(activity["condition"], "events");
    assert_eq!(activity["count"], 500);

    // The mute is over: no column stays, and the next events make no other signal.
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM issues WHERE mute_condition IS NULL AND mute_target IS NULL \
             AND mute_baseline IS NULL AND muted_at IS NULL"
        )
        .await,
        1
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issues WHERE is_regression = TRUE")
            .await,
        0
    );
    send(&mut app, &noise(200, 1)).await;
    assert_eq!(signals(&app, "regression").await, 1);
}

/// The door holds the repeats of a loop and sends them as one record with a count.
#[laravel::test]
async fn one_record_with_many_events_ends_a_mute(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(150, 1)).await;
    mute(&app, "events", 1000, "2026-12-11 10:00:00").await;

    send(&mut app, &noise(900, 1)).await;
    assert_eq!(status(&app).await, "muted");
    send(&mut app, &noise(100, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(signals(&app, "regression").await, 1);
}

#[laravel::test]
async fn a_mute_until_more_users_counts_each_new_user_one_time(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(3, 3)).await;
    mute(&app, "users", 2, "2026-12-11 10:00:00").await;

    // The same three users, and one more.
    send(&mut app, &noise(40, 4)).await;
    assert_eq!(status(&app).await, "muted");

    send(&mut app, &noise(5, 5)).await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(app.count("SELECT users_seen FROM issues").await, 5);
}

#[laravel::test]
async fn a_mute_until_events_in_one_hour_counts_the_last_60_minutes(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    no_issue_limit(&app).await;
    // The events before the mute do not count.
    app.set_time("2026-12-11T10:00:00Z");
    send(&mut app, &noise(90, 1)).await;
    app.set_time("2026-12-11T10:00:01Z");
    mute(&app, "events_per_hour", 100, "2026-12-11 10:00:01").await;

    // 60 events each 61 minutes: more than 100 events, but never in one hour.
    for hour in 0..3 {
        app.set_time(&format!("2026-12-11T1{hour}:0{hour}:30Z"));
        send(&mut app, &noise(60, 1)).await;
        assert_eq!(status(&app).await, "muted", "round {hour}");
    }

    // 40 more events, 59 minutes after the last 60. The clock hour changes between them.
    app.set_time("2026-12-11T13:01:29Z");
    send(&mut app, &noise(39, 1)).await;
    assert_eq!(status(&app).await, "muted");
    send(&mut app, &noise(1, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
}

#[laravel::test]
async fn a_mute_until_events_in_one_hour_counts_the_events_with_no_details(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(1, 1)).await;
    mute(&app, "events_per_hour", 1000, "2026-12-11 10:00:00").await;

    send(&mut app, &noise(600, 1)).await;
    app.set_time("2026-12-11T10:30:00Z");
    send(&mut app, &noise(399, 1)).await;
    assert_eq!(status(&app).await, "muted");
    send(&mut app, &noise(1, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
}

#[laravel::test]
async fn a_mute_with_no_count_stays(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(1, 1)).await;
    app.exec("UPDATE issues SET status = 'muted'").await;

    send(&mut app, &noise(300, 50)).await;
    assert_eq!(status(&app).await, "muted");
    assert_eq!(signals(&app, "regression").await, 0);
}

/// A rise of the level of a muted issue and the end of the mute give one signal.
#[laravel::test]
async fn an_event_that_ends_the_mute_and_raises_the_level_writes_one_signal(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(1, 1)).await;
    mute(&app, "events", 1, "2026-12-11 10:00:00").await;

    let mut events = noise(1, 1);
    events[0]["level"] = json!("fatal");
    send(&mut app, &events).await;

    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(signals(&app, "regression").await, 1);
    assert_eq!(signals(&app, "escalation").await, 0);
    let data = app
        .text("SELECT CAST(data AS VARCHAR(500)) FROM issue_signals WHERE kind = 'regression'")
        .await
        .unwrap();
    let data: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        (&data["level"], &data["previous_level"]),
        (&json!("fatal"), &json!("error"))
    );
}
