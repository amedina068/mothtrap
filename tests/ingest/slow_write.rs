//! A write that reaches the time limit. The worker writes a smaller part of the batch, so one slow
//! batch does not stop it. The tests make each insert of an event slow with a trigger. A locked
//! database is not a slow database: the worker does not make the batch smaller for it.

use std::time::{Duration, Instant};

use crate::ingest_support::*;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Makes each insert of an event that matches `when` take about `time`. Postgres sleeps. SQLite
/// has no sleep, so it counts rows.
async fn slow_inserts(app: &TestApp, time: Duration, when: &str) {
    if app.backend == Backend::Postgres {
        app.exec(&format!(
            "CREATE OR REPLACE FUNCTION slow_insert() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN PERFORM pg_sleep({}); RETURN NEW; END $$",
            time.as_secs_f64()
        ))
        .await;
        app.exec(&format!(
            "CREATE TRIGGER slow_insert BEFORE INSERT ON events FOR EACH ROW WHEN ({when}) \
             EXECUTE FUNCTION slow_insert()"
        ))
        .await;
        return;
    }

    let rows = |rows: u64| {
        format!("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c LIMIT {rows}) SELECT COUNT(*) FROM c")
    };
    let sample = 200_000;
    // The fastest of some samples, so another test that runs now does not make the insert short.
    let mut fastest = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        app.count(&rows(sample)).await;
        fastest = fastest.min(start.elapsed());
    }
    let count = sample as f64 * time.as_secs_f64() / fastest.as_secs_f64();
    app.exec(&format!(
        "CREATE TRIGGER slow_insert BEFORE INSERT ON events WHEN {when} BEGIN {}; END",
        rows(count as u64)
    ))
    .await;
}

/// Runs the worker until the spool is empty, as the ticks do after each error. Returns the number
/// of runs that stopped with an error.
async fn process_until_done(app: &TestApp) -> usize {
    for errors in 0..40 {
        if app.ingest.process().await.is_ok() {
            return errors;
        }
    }
    panic!("the worker does not finish the spool");
}

/// Sends one event with each level in one request, and gives their ids.
async fn send_levels(app: &TestApp, levels: &[&str]) -> Vec<String> {
    let events: Vec<Value> = levels
        .iter()
        .map(|level| {
            let mut event = error_event(&new_id(), "KeyError", "refund", 10);
            event["level"] = json!(level);
            event
        })
        .collect();
    let answer = app.send(batch_request(INGEST_KEY, &events)).await;
    assert!(answer.status.is_success(), "{}", answer.text);

    events
        .iter()
        .map(|event| event["event_id"].as_str().expect("an id").to_owned())
        .collect()
}

/// The ids of the stored events, in the order of the rows.
async fn stored_ids() -> Vec<String> {
    db::query!("SELECT CAST(event_id AS TEXT) FROM events ORDER BY id")
        .select_as::<String>()
        .await
        .expect("the events")
}

/// The number of records in the dead-letter folder.
fn dead_letters(app: &TestApp) -> usize {
    std::fs::read_dir(app.spool_dir().join("dead-letter")).map_or(0, Iterator::count)
}

fn report(app: &TestApp) -> Value {
    app.state.metrics().report(&app.state.now(), app.state.spool())
}

#[laravel::test]
async fn a_batch_that_is_too_slow_in_full_is_written_in_parts(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        let sent = send_levels(&app, &["error"; 8]).await;
        slow_inserts(&app, Duration::from_millis(500), "NEW.level = 'error'").await;
        app.ingest.set_write_time_limit(Duration::from_millis(1500)).await;

        let errors = process_until_done(&app).await;

        assert!(errors >= 1, "the full batch must reach the time limit");
        assert_eq!(stored_ids().await, sent);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 8);
        let report = report(&app);
        assert_eq!(report["totals"]["duplicates"], 0);
        assert_eq!(report["events_dropped_total"]["db_unknown"], 0);
        assert_eq!(dead_letters(&app), 0);
    }
}

#[laravel::test]
async fn a_database_that_is_slow_for_some_time_does_not_lose_an_event(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        let sent = send_levels(&app, &["error"]).await;
        slow_inserts(&app, Duration::from_millis(3000), "NEW.level = 'error'").await;
        app.ingest.set_write_time_limit(Duration::from_millis(300)).await;

        for _ in 0..2 {
            let error = app.ingest.process().await.expect_err("the write is too slow");
            assert!(error.to_string().contains("did not end"), "{error}");
        }
        // The database is fast again.
        let table = if app.backend == Backend::Postgres { " ON events" } else { "" };
        app.exec(&format!("DROP TRIGGER slow_insert{table}")).await;
        process_until_done(&app).await;

        assert_eq!(stored_ids().await, sent);
        assert_eq!(dead_letters(&app), 0);
    }
}

#[laravel::test]
async fn an_event_that_is_always_too_slow_goes_to_the_dead_letter_folder(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        let sent = send_levels(&app, &["error", "fatal", "error"]).await;
        slow_inserts(&app, Duration::from_millis(3000), "NEW.level = 'fatal'").await;
        app.ingest.set_write_time_limit(Duration::from_millis(150)).await;

        let errors = process_until_done(&app).await;

        assert!(errors >= 4, "{errors}");
        assert_eq!(stored_ids().await, [sent[0].clone(), sent[2].clone()]);
        let report = report(&app);
        assert_eq!(report["events_dropped_total"]["db_unknown"], 1);
        assert_eq!(dead_letters(&app), 1);
    }
}

/// A wait for a lock of Postgres ends before the time limit of the write.
#[laravel::test]
async fn a_batch_has_a_time_limit_for_each_wait_for_a_lock(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        if app.backend != Backend::Postgres {
            continue;
        }
        app.exec(
            "CREATE FUNCTION check_lock_limit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
             IF current_setting('lock_timeout') <> '600ms' THEN RAISE EXCEPTION 'no limit'; END IF; \
             RETURN NEW; END $$",
        )
        .await;
        app.exec(
            "CREATE TRIGGER check_lock_limit BEFORE INSERT ON events FOR EACH ROW EXECUTE FUNCTION check_lock_limit()",
        )
        .await;
        app.ingest.set_write_time_limit(Duration::from_millis(1200)).await;
        let sent = send_levels(&app, &["error"]).await;

        app.ingest.process().await.expect("the write has the lock limit");

        assert_eq!(stored_ids().await, sent);
    }
}

/// The folder of the SQLite file of the lock test.
fn lock_database_dir() -> std::path::PathBuf {
    root().join(format!("target/testing/slow-write-lock-{}", std::process::id()))
}

/// An app on an SQLite file with WAL, so a second connection can hold the write lock.
fn file_sqlite_app() -> Application {
    let dir = lock_database_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", dir.join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

#[laravel::test(app = file_sqlite_app)]
async fn a_locked_database_keeps_the_size_of_the_batch(application: Application) -> laravel::Result<()> {
    application.command("migrate --force").await.assert_successful();
    let app = TestApp::new(&application).await;
    let sent = send_levels(&app, &["error"; 8]).await;
    // The busy timeout of 5 seconds ends the wait, long before the time limit of the write.
    app.ingest.set_write_time_limit(Duration::from_secs(60)).await;

    let mut lock = db::default_connection()?.begin().await?;
    db::query!(&mut lock, "UPDATE issues SET id = id WHERE 1 = 0")
        .update()
        .await?;
    let error = app.ingest.process().await.expect_err("the database is locked");
    assert!(!error.to_string().contains("did not end"), "{error}");
    lock.rollback().await?;

    app.ingest.process().await.expect("the worker writes");
    assert_eq!(stored_ids().await, sent);
    let report = report(&app);
    assert_eq!(report["worker"]["batches"], 1);
    assert_eq!(dead_letters(&app), 0);

    std::fs::remove_dir_all(lock_database_dir())?;
    Ok(())
}
