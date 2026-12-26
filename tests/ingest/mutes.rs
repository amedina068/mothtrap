//! The mutes that the ingest ends: "until it gets worse" and "until N more events".

use app::actions::issues::{self, IssueStateChange, StateChangeInput};
use app::models::{IssueId, IssueStatus, MuteCondition, Project, User};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::discards::owner;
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

/// Mutes the issue until `target` more events, as `actions::issues::change_one` does.
async fn mute(app: &TestApp, target: i64, at: &str) {
    set_mute(app, "events", target, None, at).await;
}

/// Mutes the issue until it gets worse. `usual` is the busiest hour before the mute.
/// `tests/issue_states.rs` tests how the mute finds it.
async fn mute_until_worse(app: &TestApp, usual: i64, at: &str) {
    set_mute(app, "worse", (usual * 10).max(50), Some(usual), at).await;
}

async fn set_mute(app: &TestApp, condition: &str, target: i64, usual: Option<i64>, at: &str) {
    let usual = usual.map_or_else(|| "NULL".to_owned(), |usual| usual.to_string());
    app.exec(&format!(
        "UPDATE issues SET status = 'muted', mute_condition = '{condition}', mute_target = {target}, \
         mute_usual = {usual}, mute_baseline = times_seen, muted_at = '{at}' WHERE title LIKE 'NoiseError%'"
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
    mute(&app, 500, "2026-12-11 10:00:00").await;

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
    let ended = json!({ "condition": "events", "count": 500, "muted_at": "2026-12-11T10:00:00Z" });
    assert_eq!(data["mute"], ended);

    let activity = app
        .text("SELECT CAST(data AS VARCHAR(500)) FROM issue_activity WHERE type = 'unmuted' AND user_id IS NULL")
        .await
        .unwrap();
    let activity: Value = serde_json::from_str(&activity).unwrap();
    for key in ["condition", "count", "muted_at"] {
        assert_eq!(activity[key], ended[key], "{key}");
    }

    // The mute is over: no column stays, and the next events make no other signal.
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM issues WHERE mute_condition IS NULL AND mute_target IS NULL \
             AND mute_usual IS NULL AND mute_baseline IS NULL AND muted_at IS NULL"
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

/// Eight clients send at the same time. The mute ends one time, at its exact count, and each event counts.
#[laravel::test]
async fn parallel_requests_end_a_mute_one_time_at_its_count(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(1, 1)).await;

    // Each round has its own hour, so the limits of the minute start again.
    for (round, condition) in [(1, "events"), (2, "worse")] {
        app.set_time(&format!("2026-12-11T1{round}:30:00Z"));
        set_mute(&app, condition, 100, Some(10), &format!("2026-12-11 1{round}:29:00")).await;
        for count in [99, 41] {
            let bodies: Vec<Vec<Value>> = (0..8)
                .map(|client| noise(count / 8 + usize::from(client < count % 8), 3))
                .collect();
            let answers =
                futures_util::future::join_all(bodies.iter().map(|events| app.send(batch_request(INGEST_KEY, events))))
                    .await;
            for (answer, events) in answers.iter().zip(&bodies) {
                assert_eq!(answer.json["accepted"], events.len(), "{condition}");
            }
            app.process().await;
            let expected = if count == 99 { "muted" } else { "unresolved" };
            assert_eq!(status(&app).await, expected, "{condition}");
        }
        assert_eq!(signals(&app, "regression").await, round, "{condition}");
        let data =
            "SELECT CAST(data AS VARCHAR(500)) FROM issue_signals WHERE kind = 'regression' ORDER BY id DESC LIMIT 1";
        let data: Value = serde_json::from_str(&app.text(data).await.unwrap()).unwrap();
        assert_eq!(data["mute"]["count"], 100, "{condition}");
    }
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 1 + 2 * 140);
}

/// The door holds the repeats of a loop and sends them as one record with a count.
#[laravel::test]
async fn one_record_with_many_events_ends_a_mute(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(150, 1)).await;
    mute(&app, 1000, "2026-12-11 10:00:00").await;

    send(&mut app, &noise(900, 1)).await;
    assert_eq!(status(&app).await, "muted");
    send(&mut app, &noise(100, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
    assert_eq!(signals(&app, "regression").await, 1);
}

#[laravel::test]
async fn an_issue_comes_back_when_the_last_60_minutes_are_worse(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    no_issue_limit(&app).await;
    // The events before the mute do not count.
    app.set_time("2026-12-11T10:00:00Z");
    send(&mut app, &noise(90, 1)).await;
    app.set_time("2026-12-11T10:00:01Z");
    mute_until_worse(&app, 10, "2026-12-11 10:00:01").await;

    // 60 events each 61 minutes: more than 100 events, but never in 60 minutes.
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

    let data = app
        .text("SELECT CAST(data AS VARCHAR(500)) FROM issue_signals WHERE kind = 'regression'")
        .await
        .unwrap();
    let data: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        data["mute"],
        json!({ "condition": "worse", "count": 100, "usual": 10, "muted_at": "2026-12-11T10:00:01Z" })
    );
}

#[laravel::test]
async fn the_worse_rule_counts_the_events_with_no_details(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    send(&mut app, &noise(1, 1)).await;
    mute_until_worse(&app, 100, "2026-12-11 10:00:00").await;

    send(&mut app, &noise(600, 1)).await;
    app.set_time("2026-12-11T10:30:00Z");
    send(&mut app, &noise(399, 1)).await;
    assert_eq!(status(&app).await, "muted");
    send(&mut app, &noise(1, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
}

/// A steady error, also with nine times its busiest hour, stays quiet for days.
#[laravel::test]
async fn a_steady_error_stays_muted(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.set_time("2026-12-11T10:00:00Z");
    send(&mut app, &noise(20, 1)).await;
    mute_until_worse(&app, 20, "2026-12-11 10:00:00").await;

    for day in 12..15 {
        for hour in 0..4 {
            app.set_time(&format!("2026-12-{day}T0{hour}:00:00Z"));
            send(&mut app, &noise(if hour == 2 { 180 } else { 19 }, 1)).await;
            assert_eq!(status(&app).await, "muted", "day {day}, hour {hour}");
        }
    }
    assert_eq!(signals(&app, "regression").await, 0);
}

/// Two times more events each day. The issue comes back when it has 10 times its usual hour.
#[laravel::test]
async fn an_error_that_grows_comes_back(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.set_time("2026-12-11T10:00:00Z");
    send(&mut app, &noise(10, 1)).await;
    mute_until_worse(&app, 10, "2026-12-11 10:00:00").await;

    for (day, events, expected) in [
        (12, 20, "muted"),
        (13, 40, "muted"),
        (14, 80, "muted"),
        (15, 160, "unresolved"),
    ] {
        app.set_time(&format!("2026-12-{day}T10:00:00Z"));
        send(&mut app, &noise(events, 1)).await;
        assert_eq!(status(&app).await, expected, "{events} events");
    }
    assert_eq!(signals(&app, "regression").await, 1);
}

/// Some retries of a rare error are not a problem. 50 events in one hour are.
#[laravel::test]
async fn a_rare_error_comes_back_only_with_50_events_in_one_hour(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.set_time("2026-12-11T10:00:00Z");
    send(&mut app, &noise(1, 1)).await;
    mute_until_worse(&app, 1, "2026-12-11 10:00:00").await;

    app.set_time("2026-12-13T10:00:00Z");
    send(&mut app, &noise(49, 1)).await;
    assert_eq!(status(&app).await, "muted");
    app.set_time("2026-12-14T10:00:00Z");
    send(&mut app, &noise(50, 1)).await;
    assert_eq!(status(&app).await, "unresolved");
}

/// A loop of a muted issue near its target: the count of the clock hours is over the target, so the
/// ingest reads the exact window.
#[laravel::test]
async fn two_clock_hours_over_the_target_are_not_worse(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.set_time("2026-12-11T09:00:00Z");
    send(&mut app, &noise(1, 1)).await;
    mute_until_worse(&app, 10, "2026-12-11 09:00:00").await;

    app.set_time("2026-12-11T10:01:00Z");
    send(&mut app, &noise(90, 1)).await;
    app.set_time("2026-12-11T11:59:00Z");
    send(&mut app, &noise(90, 1)).await;
    assert_eq!(status(&app).await, "muted");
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
    mute(&app, 1, "2026-12-11 10:00:00").await;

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

/// Mutes the issue as the "Mute" button does, and returns the number of events that ends the mute.
async fn click_mute(app: &TestApp, user: &User, project: &Project) -> laravel::Result<i64> {
    let mute = IssueStateChange::from_input(&StateChangeInput {
        status: Sometimes::Present(IssueStatus::Muted),
        in_release: None,
        in_next_release: Sometimes::Missing,
        muted_until: None,
        mute_condition: Some(MuteCondition::Worse),
        mute_count: None,
        assignee_id: Sometimes::Missing,
    })?;
    let id = IssueId::new(app.count("SELECT id FROM issues").await);
    issues::change_one(project, id, user, &mute).await?;

    Ok(app.count("SELECT mute_target FROM issues").await)
}

/// Sends 15 events each minute, mutes the issue at `age` seconds until it gets worse, and sends the
/// same rate for one more hour. Then the rate is not worse, so the mute must stay.
async fn mute_a_steady_error(laravel: &Application, age: i64) -> laravel::Result<()> {
    let mut app = TestApp::new(laravel).await;
    no_issue_limit(&app).await;
    let (user, project) = owner().await?;
    let start: Timestamp = T0.parse()?;
    let set_time = |app: &TestApp, second: i64| {
        let at = start + second.seconds();
        laravel.travel_to(at);
        app.set_time(&at.to_string());
    };

    for second in (0..=age).step_by(4) {
        set_time(&app, second);
        send(&mut app, &noise(1, 1)).await;
    }
    let target = click_mute(&app, &user, &project).await?;

    for minute in 1..=61 {
        set_time(&app, age + minute * 60);
        send(&mut app, &noise(15, 1)).await;
        assert_eq!(status(&app).await, "muted", "minute {minute}, target {target}");
    }

    // The usual hour has 900 events, so 10 times more still ends the mute.
    assert!((6_000..=10_000).contains(&target), "{target}");

    Ok(())
}

/// A person often mutes an error some seconds after its first event.
#[laravel::test]
async fn a_steady_error_of_40_seconds_stays_muted(laravel: Application) -> laravel::Result<()> {
    mute_a_steady_error(&laravel, 40).await
}

#[laravel::test]
async fn a_steady_error_of_2_minutes_stays_muted(laravel: Application) -> laravel::Result<()> {
    mute_a_steady_error(&laravel, 120).await
}

#[laravel::test]
async fn a_steady_error_of_9_minutes_stays_muted(laravel: Application) -> laravel::Result<()> {
    mute_a_steady_error(&laravel, 540).await
}

/// An error with one event each hour starts a storm. A person mutes it after `age` seconds, and the
/// storm continues for `minutes` at the same rate. The last rare event is some minutes before the
/// storm, so it must not make the rate of the storm smaller.
async fn mute_a_storm_of_an_old_error(
    laravel: &Application,
    per_minute: usize,
    age: i64,
    minutes: i64,
) -> laravel::Result<()> {
    let mut app = TestApp::new(laravel).await;
    let (user, project) = owner().await?;
    let start: Timestamp = T0.parse()?;
    let set_time = |app: &TestApp, second: i64| {
        let at = start + second.seconds();
        laravel.travel_to(at);
        app.set_time(&at.to_string());
    };

    for hour in 0..5 {
        set_time(&app, hour * 3600);
        send(&mut app, &noise(1, 1)).await;
    }
    let storm = 4 * 3600 + 8 * 60;
    let step = 4;
    for second in (0..age).step_by(step) {
        set_time(&app, storm + second);
        send(&mut app, &noise(per_minute * step / 60, 1)).await;
    }
    set_time(&app, storm + age);
    let target = click_mute(&app, &user, &project).await?;

    for minute in 1..=minutes {
        set_time(&app, storm + age + minute * 60);
        send(&mut app, &noise(per_minute, 1)).await;
        assert_eq!(status(&app).await, "muted", "minute {minute}, target {target}");
    }

    // The mute promises 10 times the usual hour. A storm of less than one minute has a smaller count.
    let promise = i64::try_from(per_minute * 60 * 10).expect("a small count");
    assert!(
        (promise / 2..=promise * 5 / 4).contains(&target),
        "{target}, not {promise}"
    );

    Ok(())
}

#[laravel::test]
async fn a_new_storm_of_an_old_error_stays_muted(laravel: Application) -> laravel::Result<()> {
    mute_a_storm_of_an_old_error(&laravel, 75, 40, 61).await
}

/// The limit of the issue stores 100 events of each minute and only counts the others.
#[laravel::test]
async fn a_new_storm_over_the_limit_of_the_issue_stays_muted(laravel: Application) -> laravel::Result<()> {
    mute_a_storm_of_an_old_error(&laravel, 240, 40, 0).await
}

#[laravel::test]
async fn a_slower_storm_of_some_minutes_keeps_the_promise_of_the_mute(laravel: Application) -> laravel::Result<()> {
    mute_a_storm_of_an_old_error(&laravel, 30, 120, 0).await
}
