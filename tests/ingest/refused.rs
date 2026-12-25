//! An event that the database refuses must not stop the worker. Each test
//! runs on SQLite, and also on Postgres when `TEST_DATABASE_URL` is a Postgres URL.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use crate::ingest_support::*;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The environment that the test trigger or constraint refuses.
const REFUSED_ENV: &str = "refuse-me";

fn report(app: &TestApp) -> Value {
    app.state.metrics().report(&app.state.now(), app.state.spool())
}

fn dropped(app: &TestApp, reason: &str) -> u64 {
    report(app)["events_dropped_total"][reason]
        .as_u64()
        .unwrap_or_else(|| panic!("no events_dropped_total.{reason}"))
}

/// Makes the database refuse each event with `environment = 'refuse-me'`.
/// Postgres gets a CHECK constraint (SQLSTATE 23514). SQLite cannot add a
/// constraint to a table, so it gets a trigger that raises ABORT
/// (`SQLITE_CONSTRAINT_TRIGGER`).
async fn refuse_environment(app: &TestApp) {
    match app.backend {
        Backend::Postgres => {
            app.exec(&format!(
                "ALTER TABLE events ADD CONSTRAINT test_refuse CHECK (environment IS NULL OR environment <> '{REFUSED_ENV}')"
            ))
            .await;
        }
        Backend::Sqlite => {
            app.exec(&format!(
                "CREATE TRIGGER test_refuse BEFORE INSERT ON events \
                 WHEN NEW.environment = '{REFUSED_ENV}' \
                 BEGIN SELECT RAISE(ABORT, 'refused by the test'); END"
            ))
            .await;
        }
    }
}

fn event_in(environment: &str) -> Value {
    let mut event = error_event(&new_id(), "RefusedError", "f", 1);
    event["environment"] = json!(environment);
    event
}

/// A batch of one event with a NUL in the title. Postgres refused it
/// (SQLSTATE 22021), and the worker tried again with no end.
#[laravel::test]
async fn an_event_with_nul_is_written_with_no_nul(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let raw = format!(
            r#"{{"items":[{{"type":"event","id":"{}","data":{{"platform":"python","message":"Bad\u0000 input","exceptions":[{{"type":"Nul\u0000Error","message":"x\u0000y"}}],"tags":{{"te\u0000nant":"ac\u0000me"}},"release":"shop@1.0\u0000","environment":"prod\u0000"}}}}]}}"#,
            new_id()
        );
        let authorization = format!("Bearer {INGEST_KEY}");
        let answer = app
            .send(post_with(
                BATCH_URI,
                &[("content-type", "application/json"), ("authorization", &authorization)],
                raw.into_bytes(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
        app.process().await;

        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
        let title = app.text("SELECT title FROM issues").await.unwrap();
        assert!(!title.contains('\0'), "{title:?}");
        assert!(title.contains("NulError"), "{title:?}");
        assert_eq!(
            app.text("SELECT \"key\" || '=' || \"value\" FROM event_tags WHERE \"key\" = 'tenant'")
                .await
                .as_deref(),
            Some("tenant=acme")
        );
        assert_eq!(
            app.text("SELECT \"release\" FROM events").await.as_deref(),
            Some("shop@1.0")
        );
        assert_eq!(app.state.spool().pending(), 0);
    }
}

/// A batch of one refused event, then a batch of one good event.
#[laravel::test]
async fn a_refused_event_alone_is_dropped_and_counted(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        refuse_environment(&app).await;

        let answer = send_event(&app, &event_in(REFUSED_ENV)).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
        assert_eq!(app.process().await, 1, "{:?}", app.backend);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 0);

        let answer = send_event(&app, &event_in("production")).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
        app.process().await;

        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
        assert_eq!(dropped(&app, "db_refused"), 1);
        assert_eq!(dropped(&app, "db_unknown"), 0);
        assert_eq!(report(&app)["totals"]["dropped"], 1);
        assert_eq!(report(&app)["totals"]["processed"], 1);
        assert_eq!(app.state.spool().pending(), 0);
    }
}

/// One batch with a refused event between two good events. The worker
/// writes the batch one event at a time and drops the refused event.
#[laravel::test]
async fn a_refused_event_in_a_batch_does_not_stop_the_next_events(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        refuse_environment(&app).await;
        for environment in ["production", REFUSED_ENV, "staging"] {
            let answer = send_event(&app, &event_in(environment)).await;
            assert_eq!(answer.status, StatusCode::ACCEPTED);
        }
        assert_eq!(app.process().await, 3);

        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
        assert_eq!(
            app.count(&format!(
                "SELECT COUNT(*) FROM events WHERE environment = '{REFUSED_ENV}'"
            ))
            .await,
            0
        );
        assert_eq!(dropped(&app, "db_refused"), 1);
        assert_eq!(report(&app)["totals"]["processed"], 2);
        assert_eq!(report(&app)["worker"]["last_error"], Value::Null);
        assert_eq!(app.state.spool().pending(), 0);
    }
}

/// A duplicate counts one time, under `duplicate` only.
#[laravel::test]
async fn a_duplicate_counts_only_as_a_duplicate(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event = error_event(&new_id(), "E", "f", 1);
        for _ in 0..2 {
            let answer = send_event(&app, &event).await;
            assert_eq!(answer.status, StatusCode::ACCEPTED);
        }
        app.process().await;

        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
        let report = report(&app);
        assert_eq!(report["events_dropped_total"]["duplicate"], 1);
        assert_eq!(report["totals"]["duplicates"], 1);
        assert_eq!(report["totals"]["dropped"], 1);
        let reasons = report["events_dropped_total"].as_object().unwrap();
        let sum: u64 = reasons.values().map(|v| v.as_u64().unwrap()).sum();
        assert_eq!(sum, 1, "{reasons:?}");
    }
}

/// An error that is not in a known class (a trigger that raises P0001).
/// The worker tries the event 5 times, then moves it to the dead-letter
/// folder, and writes the next event. Only Postgres can raise such an
/// error from a trigger.
#[laravel::test]
async fn an_unknown_error_moves_the_event_to_the_dead_letter_folder(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    if app.backend != Backend::Postgres {
        eprintln!("TEST_DATABASE_URL is not a Postgres URL. The Postgres test does not run.");
        return;
    }
    app.exec(&format!(
        "CREATE FUNCTION test_unknown() RETURNS trigger AS $$ \
         BEGIN IF NEW.environment = '{REFUSED_ENV}' THEN RAISE EXCEPTION 'not this one'; END IF; RETURN NEW; END \
         $$ LANGUAGE plpgsql; \
         CREATE TRIGGER test_unknown BEFORE INSERT ON events FOR EACH ROW EXECUTE FUNCTION test_unknown()"
    ))
    .await;
    for event in [event_in("production"), event_in(REFUSED_ENV), event_in("staging")] {
        let answer = send_event(&app, &event).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
    }

    // Attempts 1 to 4 fail. The first event is written in attempt 1.
    for attempt in 1..=4 {
        let error = app.ingest.process().await.unwrap_err();
        assert!(error.to_string().contains("P0001"), "{attempt}: {error}");
        assert!(!error.to_string().contains("not this one"), "{error}");
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
    }
    // Attempt 5 moves the event to the dead-letter folder.
    app.ingest.process().await.expect("attempt 5 writes");

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
    assert_eq!(dropped(&app, "db_unknown"), 1);
    assert_eq!(dropped(&app, "duplicate"), 0);
    assert_eq!(app.state.spool().pending(), 0);

    let files: Vec<_> = std::fs::read_dir(app.spool_dir().join("dead-letter"))
        .expect("the dead-letter folder")
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let bytes = std::fs::read(&files[0]).unwrap();
    let (meta, raw) = app::ingest::pipeline::worker::split_record(&bytes).expect("a spool record");
    assert_eq!(meta.project_id, 1);
    let stored: Value = serde_json::from_slice(raw).unwrap();
    assert_eq!(stored["environment"], REFUSED_ENV);
}

/// The end of each record in the first segment file: `[length][CRC][bytes]`.
fn record_ends(app: &TestApp) -> Vec<u64> {
    let bytes = std::fs::read(app.spool_dir().join("segment-00000000000000000001.log")).unwrap();
    let mut ends = Vec::new();
    let mut at = 0;
    while let Some(length) = bytes.get(at..at + 4) {
        at += 8 + u32::from_le_bytes(length.try_into().unwrap()) as usize;
        ends.push(at as u64);
    }
    ends
}

/// The process stopped while the worker read a batch. The mark tells it, and each event is written.
#[laravel::test]
async fn the_events_of_a_batch_that_stopped_the_process_are_written(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for environment in ["one", "two", "three"] {
        send_event(&app, &event_in(environment)).await;
    }
    let ends = record_ends(&app);
    let mark = app.spool_dir().join("attempt");
    std::fs::write(&mark, format!("1 {} 1 {} 2\n", ends[0], ends[2])).unwrap();

    let mut app = app.restart().await;
    assert_eq!(app.process().await, 3);

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 3);
    assert_eq!(dropped(&app, "crashed"), 0);
    assert!(!mark.exists());
}

/// An event that stops the process stayed at the start of the spool, so the process stopped again
/// after each restart. After two stops, the worker takes the event away.
#[laravel::test]
async fn an_event_that_stops_the_process_two_times_goes_away(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    // An `sdk` object with the marks of a deploy: the commands of the docs must send an event.
    let mut event = event_in("bad");
    event["release"] = json!("shop@1.0");
    let batch = json!({
        "sdk": {"name": "x", "version": "1", "item": "deploy"},
        "items": [{"type": "event", "id": event["event_id"], "data": event}],
    });
    let answer = app
        .send(post_with(
            BATCH_URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &format!("Bearer {INGEST_KEY}")),
            ],
            serde_json::to_vec(&batch).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);
    send_event(&app, &event_in("good")).await;
    let end = record_ends(&app)[0];
    let mark = app.spool_dir().join("attempt");

    // Two stops on the first event.
    std::fs::write(&mark, format!("1 {end} 1 {end} 2\n")).unwrap();
    let mut app = app.restart().await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
    assert_eq!(
        app.text("SELECT environment FROM events").await.as_deref(),
        Some("good")
    );
    assert_eq!(dropped(&app, "crashed"), 1);
    assert_eq!(app.state.spool().pending(), 0);
    assert!(!mark.exists());
    let files: Vec<_> = std::fs::read_dir(app.spool_dir().join("dead-letter"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);

    // The commands of the docs make a request that stores the event with its id.
    let (_, commands) = include_str!("../../docs/ingest-health.md")
        .split_once("id=$(")
        .expect("the commands of the docs");
    let (commands, _) = commands
        .split_once(" |\n  curl ")
        .expect("the curl command of the docs");
    let output = std::process::Command::new("sh")
        .args(["-c", &format!("file=$1; id=$({commands}"), "sh"])
        .arg(&files[0])
        .output()
        .unwrap();
    let body: Value = serde_json::from_slice(&output.stdout).expect("a JSON body");
    for processed in [1, 1] {
        let answer = app
            .send(post_with(
                "/api/ingest/v1/batch",
                &[
                    ("content-type", "application/json"),
                    ("authorization", &format!("Bearer {INGEST_KEY}")),
                ],
                serde_json::to_vec(&body).unwrap(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
        assert_eq!(app.process().await, processed);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
    }
    assert_eq!(dropped(&app, "duplicate"), 1);
}

/// The disk refuses the file, so the event is lost. It must not stay at the start of the spool.
#[laravel::test]
async fn an_event_that_stops_the_process_goes_away_with_no_dead_letter_folder(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for environment in ["bad", "good"] {
        send_event(&app, &event_in(environment)).await;
    }
    let end = record_ends(&app)[0];
    let mark = app.spool_dir().join("attempt");
    std::fs::write(&mark, format!("1 {end} 1 {end} 2\n")).unwrap();
    // A file with the name of the folder.
    std::fs::write(app.spool_dir().join("dead-letter"), "").unwrap();

    let mut app = app.restart().await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
    assert_eq!(dropped(&app, "crashed"), 1);
    assert!(!mark.exists());
}
