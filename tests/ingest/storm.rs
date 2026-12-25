//! The storms: one issue that loops, and the events that the ingest loses.

use app::ingest::Ingest;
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
        assert_eq!((seen, sampled), (14, 9));
    }
}

/// `count` copies of `data`, each one with its own id.
fn copies(data: &Value, count: usize) -> Vec<Value> {
    (0..count)
        .map(|_| {
            let mut event = data.clone();
            event["event_id"] = json!(new_id());
            event
        })
        .collect()
}

/// A loop of the first event fills the limit of its issue. The second event is another error, so it
/// must make its own issue. An attacker with the public key of a page can send each first event.
#[laravel::test]
async fn a_loop_never_hides_another_error(laravel: Application) {
    let real = |function: &str| {
        json!({ "platform": "php", "exceptions": [{ "type": "PayError", "message": "a is null", "frames": [
            { "file": "app/Pay.php", "function": function, "line": 1, "in_app": true }
        ]}]})
    };
    let with = |function: &str, key: &str, value: Value| {
        let mut event = real(function);
        event[key] = value;
        event
    };
    let marker = |message: &str| json!({ "fingerprint": ["{{ default }}\u{0}"], "message": message });
    // The grouping reads about 2,048 bytes of a message.
    let long = |end: &str| json!({ "message": format!("7{} {end}{}", " a".repeat(1010), " a".repeat(3000)) });

    let cases = [
        (
            "an exception as an array",
            with(
                "pay",
                "exceptions",
                json!([[
                    "PayError",
                    "a is null",
                    [["app/Pay.php", null, null, "pay", 1, null, true]]
                ]]),
            ),
            real("pay"),
        ),
        (
            "a key with NUL",
            with("refund", "fingerprint\u{0}", json!(["junk"])),
            real("refund"),
        ),
        (
            "a marker with NUL",
            marker("The disk is full"),
            marker("The host is gone"),
        ),
        ("a long message", long("disk"), long("host")),
    ];

    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(3)).await;
    let mut issues = 0;
    for (minute, (name, looped, other)) in (1..).zip(cases) {
        // One case in each minute, so the cases do not share a count.
        app.set_time(&format!("2026-12-11T10:{minute:02}:00Z"));
        assert_eq!(accepted(&app, &copies(&looped, 12)).await, 12, "{name}");
        assert_eq!(accepted(&app, &copies(&other, 1)).await, 1, "{name}");
        app.process().await;

        let now = app.count("SELECT COUNT(*) FROM issues").await;
        assert_eq!(now - issues, 2, "{name}: the other error has no issue");
        issues = now;
    }
}

/// The SDK did not get the answer, so it sends the same batch again.
#[laravel::test]
async fn a_batch_that_comes_two_times_counts_one_time(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    threshold_rule(&app, 60, 5).await;
    let events = a_loop(50);

    // Before the worker reads the first batch.
    accepted(&app, &events).await;
    accepted(&app, &events).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (50, 45, 5));

    // After it, and in the next minute.
    accepted(&app, &events).await;
    app.process().await;
    app.set_time("2026-12-11T10:01:10Z");
    accepted(&app, &events).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (50, 45, 5));
    assert_eq!(app.count("SELECT SUM(count) FROM issue_hourly_counts").await, 50);
    assert_eq!(app.count(THRESHOLD_SIGNALS).await, 0);

    // Another project can use the same ids.
    app.send(batch_request(OTHER_PROJECT_KEY, &events)).await;
    app.process().await;
    assert_eq!(app.count("SELECT SUM(times_seen) FROM issues").await, 100);
}

const THRESHOLD_SIGNALS: &str = "SELECT COUNT(*) FROM issue_signals WHERE kind = 'threshold'";

/// A threshold rule of project 1 for `count` events in `minutes`.
async fn threshold_rule(app: &TestApp, count: i64, minutes: i64) {
    app.exec(&format!(
        "INSERT INTO alert_rules (project_id, name, \"trigger\", threshold_count, threshold_window_minutes, \
         cooldown_minutes, is_active, created_at, updated_at) VALUES \
         (1, 'Spike', 'threshold', {count}, {minutes}, 60, true, '2026-12-11 09:00:00', '2026-12-11 09:00:00')"
    ))
    .await;
    app.reload().await;
}

#[laravel::test]
async fn a_burst_across_a_minute_change_fires_a_threshold_rule(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(10)).await;
    threshold_rule(&app, 250, 1).await;

    // 200 events that are older than the window do not count.
    accepted(&app, &a_loop(100)).await;
    accepted(&app, &a_loop(100)).await;
    app.process().await;
    app.set_time("2026-12-11T10:01:40Z");
    accepted(&app, &a_loop(100)).await;
    accepted(&app, &a_loop(100)).await;
    app.process().await;
    assert_eq!(app.count(THRESHOLD_SIGNALS).await, 0);

    app.set_time("2026-12-11T10:02:19Z");
    accepted(&app, &a_loop(100)).await;
    app.process().await;
    assert_eq!(app.count(THRESHOLD_SIGNALS).await, 1, "300 events in 39 seconds");
}

/// The held record of a minute comes after the first events of the next minute.
#[laravel::test]
async fn a_late_record_does_not_give_the_issue_a_new_limit(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;

    app.set_time("2026-12-11T10:00:59Z");
    accepted(&app, &a_loop(20)).await;
    app.set_time("2026-12-11T10:01:00Z");
    accepted(&app, &a_loop(5)).await;
    app.process().await;
    accepted(&app, &a_loop(5)).await;
    app.process().await;

    assert_eq!(loop_counts(&app).await, (30, 20, 10));
}

const BROWSER_KEY: &str = "mtp_9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b";

async fn add_browser_key(app: &TestApp) {
    app.exec(&format!(
        "INSERT INTO project_keys (id, project_id, name, kind, public_key, scope, is_active, created_at, updated_at) \
         VALUES (90, 1, 'Browser key', 'rustybar', '{BROWSER_KEY}', 'browser', true, '2026-12-11 09:00:00', '2026-12-11 09:00:00')"
    ))
    .await;
    app.reload().await;
}

/// Sends the events with the browser key from the address.
async fn accepted_from_page(app: &TestApp, address: &str, events: &[Value]) -> i64 {
    let request = post_with(
        &format!("{BATCH_URI}?key={BROWSER_KEY}"),
        &[("content-type", "text/plain"), ("x-forwarded-for", address)],
        batch(events),
    );
    app.send(request).await.json["accepted"].as_i64().unwrap_or(0)
}

async fn set_project_limit(app: &TestApp, project: i64, limit: i64) {
    app.exec(&format!(
        "UPDATE projects SET rate_limit_per_minute = {limit}, updated_at = '2026-12-11 09:45:00' WHERE id = {project}"
    ))
    .await;
    app.reload().await;
}

/// The table of the signatures is shared. A flood of one project must not turn the limit off for
/// the others.
#[laravel::test]
async fn a_flood_of_one_project_does_not_stop_the_limit_of_another(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    set_project_limit(&app, 2, 1_000_000).await;
    set_project_limit(&app, 1, 50).await;

    let words: Vec<String> = (0..20_100_u32)
        .map(|number| {
            (0..4)
                .map(|place| char::from(b'g' + u8::try_from((number >> (place * 4)) % 16).unwrap_or(0)))
                .collect()
        })
        .collect();
    for chunk in words.chunks(100) {
        let events: Vec<Value> = chunk
            .iter()
            .map(|word| json!({ "event_id": new_id(), "message": word }))
            .collect();
        app.send(batch_request(OTHER_PROJECT_KEY, &events)).await;
    }

    assert_eq!(accepted(&app, &a_loop(100)).await, 100);
}

/// A browser key is public. Its events must not use the examples that the server key can store.
#[laravel::test]
async fn each_key_has_its_own_examples_of_an_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    add_browser_key(&app).await;

    assert_eq!(accepted_from_page(&app, "203.0.113.9", &a_loop(40)).await, 40);
    app.process().await;
    assert_eq!(loop_counts(&app).await, (40, 35, 5));

    accepted(&app, &a_loop(40)).await;
    app.process().await;
    assert_eq!(loop_counts(&app).await, (80, 70, 10));
}

/// With no bucket for the client address, the repeats of a public key take the tokens of the key and
/// of the project. The repeats of a server key stay free.
#[laravel::test]
async fn the_repeats_of_a_page_always_have_a_limit(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|settings| settings.browser_rate_limit = None)
        .await;
    set_issue_limit(&app, Some(5)).await;
    add_browser_key(&app).await;
    set_project_limit(&app, 1, 40).await;

    assert_eq!(accepted_from_page(&app, "203.0.113.9", &a_loop(100)).await, 40);

    app.set_time("2026-12-11T10:05:00Z");
    assert_eq!(accepted(&app, &a_loop(100)).await, 100);
}

/// The stop signal comes while a slow request is open, so the ticks of the shutdown can never run.
#[cfg(unix)]
#[laravel::test]
async fn the_stop_signal_writes_the_held_counts_at_once(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    accepted(&app, &a_loop(5)).await;
    accepted(&app, &a_loop(5)).await;
    app.process().await;
    accepted(&app, &a_loop(20)).await;
    assert_eq!(app.ingest.state().spool().pending(), 0, "the server holds the repeats");

    Ingest::watch_stop(&app.ingest);
    let sent = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());
    for _ in 0..500 {
        if app.ingest.state().spool().pending() > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(app.ingest.state().spool().pending(), 1);

    // The server holds no new repeat.
    accepted(&app, &a_loop(3)).await;
    assert_eq!(app.ingest.state().spool().pending(), 4);
    app.process().await;
    assert_eq!(loop_counts(&app).await, (33, 28, 5));
}

/// A clock that goes back must not stop the details of an active issue until it catches up.
#[laravel::test]
async fn an_issue_stores_its_examples_after_the_clock_goes_back(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    for minute in [30, 31, 32] {
        app.set_time(&format!("2026-12-11T10:{minute}:00Z"));
        accepted(&app, &a_loop(10)).await;
        app.process().await;
    }
    assert_eq!(loop_counts(&app).await, (30, 15, 15));

    for (minute, counts) in [(32, (40, 20, 20)), (33, (50, 25, 25))] {
        app.set_time(&format!("2026-12-11T09:{minute}:00Z"));
        accepted(&app, &a_loop(10)).await;
        app.process().await;
        assert_eq!(loop_counts(&app).await, counts);
    }

    // The limit and the retries work with the new time.
    let again = a_loop(10);
    for _ in 0..2 {
        accepted(&app, &again).await;
        app.process().await;
        assert_eq!(loop_counts(&app).await, (60, 35, 25));
    }
}

/// The write of the losses waits for the database. The held repeats must not wait with it, because
/// a process that is killed loses them.
#[laravel::test]
async fn the_held_counts_do_not_wait_for_the_write_of_the_losses(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    set_issue_limit(&app, Some(5)).await;
    set_project_limit(&app, 1, 15).await;
    accepted(&app, &a_loop(10)).await;
    assert_eq!(accepted(&app, &a_loop(10)).await, 10, "10 repeats");
    let others: Vec<Value> = (0..10).map(rare).collect();
    assert_eq!(accepted(&app, &others).await, 5, "5 lost events");
    let pending = app.ingest.state().spool().pending();

    app.ingest.flush_counts().await;
    assert_eq!(app.ingest.state().spool().pending(), pending + 1);
    assert_eq!(losses(&app, "2026-12-11 10:00:00").await, []);
    app.ingest.flush_losses().await;
    assert_eq!(losses(&app, "2026-12-11 10:00:00").await, [("project_limit", 5)]);
}

/// With no budget for the signatures, the server knows no repeat. The loop takes tokens as before.
#[laravel::test]
async fn over_the_budget_of_the_signatures_a_loop_takes_tokens(laravel: Application) {
    let mut app = TestApp::new(&laravel)
        .await
        .with_settings(|settings| settings.sign_budget = std::time::Duration::ZERO)
        .await;
    set_issue_limit(&app, Some(5)).await;
    set_project_limit(&app, 1, 60).await;

    assert_eq!(accepted(&app, &a_loop(50)).await, 50);
    assert_eq!(accepted(&app, &a_loop(50)).await, 10);
    app.process().await;
    assert_eq!(loop_counts(&app).await, (60, 55, 5), "the worker still has the limit");
}

/// The server does no work for the events of a page over the free tokens of its address. It accepts
/// the first events of the batch.
#[laravel::test]
async fn a_page_gets_the_first_events_that_fit_its_tokens(laravel: Application) {
    let mut app = TestApp::new(&laravel)
        .await
        .with_settings(|settings| settings.browser_rate_limit = Some(30))
        .await;
    set_issue_limit(&app, Some(5)).await;
    add_browser_key(&app).await;

    let mut events = a_loop(100);
    events[50] = rare(1);
    assert_eq!(accepted_from_page(&app, "203.0.113.9", &events).await, 30);
    assert_eq!(accepted_from_page(&app, "203.0.113.9", &events).await, 0);
    app.process().await;
    assert_eq!(loop_counts(&app).await, (30, 25, 5));
    assert_eq!(losses(&app, "2026-12-11 10:00:00").await, [("address_limit", 71)]);
}
