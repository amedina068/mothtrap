//! A write that reaches the time limit. The worker writes a smaller part of the batch, so one slow
//! batch does not stop it. The tests make each insert of an event slow with a trigger. A locked
//! database is not a slow database: the worker does not make the batch smaller for it.
//!
//! These tests have no `refresh_database`: each write commits and the pool has more connections, as
//! in production. A write that the time limit drops then loses only its own connection.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::ingest_support::*;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The name of the database of one test: a folder for SQLite, and a schema for Postgres.
fn database_name() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    format!(
        "slow_write_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn database_dir(name: &str) -> std::path::PathBuf {
    root().join("target/testing").join(name)
}

/// An app with its own database. Each write commits.
fn database_app() -> Application {
    let name = database_name();
    let postgres = std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|url| url.starts_with("postgres"));
    let url = match postgres {
        // The body of the test makes the schema.
        Some(url) => {
            let mark = if url.contains('?') { '&' } else { '?' };
            format!("{url}{mark}options=-c%20search_path%3D{name}")
        }
        None => {
            let dir = database_dir(&name);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("make the database folder");
            format!("sqlite://{}?mode=rwc", dir.join("database.sqlite").display())
        }
    };

    app::testing::configure_without_refresh()
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

/// Makes the tables of the database of the app, and a test ingest.
async fn set_up(application: &Application) -> TestApp {
    if let Some(schema) = schema().await {
        exec(&format!("CREATE SCHEMA {schema}")).await;
    }
    application.command("migrate --force").await.assert_successful();

    TestApp::new(application).await
}

/// The schema of the test on Postgres.
async fn schema() -> Option<String> {
    let connection = db::default_connection().expect("a connection");
    if connection.driver() != db::Driver::Postgres {
        return None;
    }

    connection
        .query("SELECT CAST(current_setting('search_path') AS TEXT)")
        .scalar::<String>()
        .await
        .expect("the search path")
}

/// Removes the database of the test.
async fn remove(app: TestApp) {
    if let Some(schema) = schema().await {
        app.exec(&format!("DROP SCHEMA {schema} CASCADE")).await;
    }
}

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

/// The worker finished each of the `sent` events one time, and the database has each event one time.
///
/// The time limit can end while the database commits. The commit then ends, but the worker does not
/// know it. The next try finds these events in the database, and the worker counts them as duplicates.
/// So a duplicate is correct here only in place of a processed event.
async fn assert_written_one_time(app: &TestApp, sent: &[String]) {
    assert_eq!(stored_ids().await, sent);
    let count = i64::try_from(sent.len()).expect("a small number");
    assert_eq!(app.count("SELECT times_seen FROM issues").await, count);
    let totals = &report(app)["totals"];
    let finished = ["processed", "duplicates"].map(|name| totals[name].as_i64().expect("a number"));
    assert_eq!(finished.iter().sum::<i64>(), count, "{totals}");
}

#[laravel::test(app = database_app)]
async fn a_batch_that_is_too_slow_in_full_is_written_in_parts(application: Application) {
    let app = set_up(&application).await;
    let sent = send_levels(&app, &["error"; 8]).await;
    slow_inserts(&app, Duration::from_millis(500), "NEW.level = 'error'").await;
    app.ingest.set_write_time_limit(Duration::from_millis(1500)).await;

    let errors = process_until_done(&app).await;

    assert!(errors >= 1, "the full batch must reach the time limit");
    assert_written_one_time(&app, &sent).await;
    assert_eq!(report(&app)["events_dropped_total"]["db_unknown"], 0);
    assert_eq!(dead_letters(&app), 0);
    remove(app).await;
}

/// A deferred trigger of Postgres runs in the commit. SQLite has no such trigger.
#[laravel::test(app = database_app)]
async fn a_commit_that_ends_after_the_time_limit_counts_one_time(application: Application) {
    let app = set_up(&application).await;
    if app.backend == Backend::Sqlite {
        return remove(app).await;
    }
    app.exec(
        "CREATE FUNCTION slow_commit() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN PERFORM pg_sleep(0.55); RETURN NULL; END $$",
    )
    .await;
    app.exec(
        "CREATE CONSTRAINT TRIGGER slow_commit AFTER INSERT ON events DEFERRABLE INITIALLY DEFERRED \
         FOR EACH ROW EXECUTE FUNCTION slow_commit()",
    )
    .await;
    // The commit of 3 events takes 1650 ms. The server ends a statement after 1875 ms.
    let sent = send_levels(&app, &["error"; 3]).await;
    app.ingest.set_write_time_limit(Duration::from_millis(1500)).await;

    let errors = process_until_done(&app).await;

    assert!(errors >= 1, "the commit must reach the time limit");
    assert_written_one_time(&app, &sent).await;
    assert_eq!(dead_letters(&app), 0);
    remove(app).await;
}

#[laravel::test(app = database_app)]
async fn a_database_that_is_slow_for_some_time_does_not_lose_an_event(application: Application) {
    let app = set_up(&application).await;
    let sent = send_levels(&app, &["error"]).await;
    slow_inserts(&app, Duration::from_millis(3000), "NEW.level = 'error'").await;
    app.ingest.set_write_time_limit(Duration::from_millis(300)).await;

    for _ in 0..2 {
        let error = app.ingest.process().await.expect_err("the write is too slow");
        assert!(error.to_string().contains("did not end"), "{error}");
    }
    // The database is fast again.
    let table = if app.backend == Backend::Postgres {
        " ON events"
    } else {
        ""
    };
    app.exec(&format!("DROP TRIGGER slow_insert{table}")).await;
    process_until_done(&app).await;

    assert_eq!(stored_ids().await, sent);
    assert_eq!(dead_letters(&app), 0);
    remove(app).await;
}

#[laravel::test(app = database_app)]
async fn an_event_that_is_always_too_slow_goes_to_the_dead_letter_folder(application: Application) {
    let app = set_up(&application).await;
    let sent = send_levels(&app, &["error", "fatal", "error"]).await;
    slow_inserts(&app, Duration::from_millis(3000), "NEW.level = 'fatal'").await;
    app.ingest.set_write_time_limit(Duration::from_millis(150)).await;

    let errors = process_until_done(&app).await;

    assert!(errors >= 4, "{errors}");
    assert_eq!(stored_ids().await, [sent[0].clone(), sent[2].clone()]);
    let report = report(&app);
    assert_eq!(report["events_dropped_total"]["db_unknown"], 1);
    assert_eq!(dead_letters(&app), 1);
    remove(app).await;
}

/// A lock of another session ends the write before its time limit: the busy timeout of 5 seconds on
/// SQLite, and `lock_timeout` on Postgres, at one half of the time limit.
#[laravel::test(app = database_app)]
async fn a_locked_database_keeps_the_size_of_the_batch(application: Application) -> laravel::Result<()> {
    let app = set_up(&application).await;
    let sent = send_levels(&app, &["error"; 8]).await;
    let (statement, limit) = match app.backend {
        Backend::Sqlite => ("UPDATE issues SET id = id WHERE 1 = 0", Duration::from_secs(60)),
        Backend::Postgres => ("LOCK TABLE events IN EXCLUSIVE MODE", Duration::from_secs(4)),
    };
    app.ingest.set_write_time_limit(limit).await;

    let mut lock = db::default_connection()?.begin().await?;
    lock.query(statement).unprepared().await?;
    for _ in 0..2 {
        let error = app.ingest.process().await.expect_err("the database is locked");
        assert!(!error.to_string().contains("did not end"), "{error}");
    }
    lock.rollback().await?;

    app.ingest.process().await.expect("the worker writes");
    assert_eq!(stored_ids().await, sent);
    assert_eq!(report(&app)["worker"]["batches"], 1);
    assert_eq!(dead_letters(&app), 0);
    remove(app).await;

    Ok(())
}
