//! The schema wait of the ingest worker. The app owns the migrations. While the `migrations`
//! table has no row for `EXPECTED_MIGRATION`, the routes still accept events into the spool, a
//! full spool answers 429, and the worker writes nothing. When the row appears, the worker
//! writes the spooled events.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::time::Duration;

use crate::ingest_support::*;
use app::ingest::WORKER_TICK;
use app::ingest::store::schema::EXPECTED_MIGRATION;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn report(app: &TestApp) -> Value {
    app.state.metrics().report(&app.state.now(), app.state.spool())
}

#[laravel::test]
async fn the_worker_waits_for_the_schema_and_keeps_the_events(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| {
            s.spool_max_bytes = 1024 * 1024;
            s.spool_project_max_percent = 100;
            // Each tick checks the schema again, so the test does not wait 2 seconds.
            s.schema_poll = Duration::ZERO;
        })
        .await;
    app.exec(&format!(
        "DELETE FROM migrations WHERE migration = '{EXPECTED_MIGRATION}'"
    ))
    .await;

    laravel.tick(WORKER_TICK).await.expect("the tick runs");
    assert_eq!(report(&app)["worker"]["status"], "waiting", "{}", report(&app));

    let small = json!({"message": "Waiting test", "platform": "python"});
    assert_eq!(send_event(&app, &small).await.status, StatusCode::ACCEPTED);
    let mut accepted = 1;

    // The spool is 1 MiB. Large events fill it, and then the ingest answers 429 with Retry-After.
    let large = json!({"message": "x".repeat(600_000), "platform": "python"});
    let refused = loop {
        let answer = send_event(&app, &large).await;
        if answer.status != StatusCode::ACCEPTED {
            break answer;
        }
        accepted += 1;
        assert!(accepted < 10, "the spool never got full");
    };
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.header("retry-after").is_some());
    let health = report(&app);
    assert_eq!(health["spool"]["full"], true, "{health}");
    assert_eq!(health["spool"]["pending_events"], accepted, "{health}");

    laravel.tick(WORKER_TICK).await.expect("the tick runs");
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 0);

    app.exec(&format!(
        "INSERT INTO migrations (migration, batch) VALUES ('{EXPECTED_MIGRATION}', 2)"
    ))
    .await;
    laravel.tick(WORKER_TICK).await.expect("the tick runs");

    let health = report(&app);
    assert_eq!(health["worker"]["status"], "running", "{health}");
    assert_eq!(health["spool"]["pending_events"], 0, "{health}");
    assert_eq!(health["totals"]["processed"], accepted, "{health}");
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, accepted);
}

#[laravel::test]
async fn the_worker_waits_when_the_database_has_no_migrations_table(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.exec("ALTER TABLE migrations RENAME TO migrations_moved").await;
    let answer = send_event(&app, &json!({"message": "No table", "platform": "python"})).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);

    laravel.tick(WORKER_TICK).await.expect("the tick runs");

    assert_eq!(report(&app)["worker"]["status"], "waiting");
    assert_eq!(app.state.spool().pending(), 1);
    // The tests can still write with no schema check.
    assert_eq!(app.process().await, 1);
}

/// The start of the ingest cannot load the key cache, for example because the database comes up
/// late. The spool still has events of the last run. The worker must not drop them as events of
/// a deleted project: it waits until the key cache loads, and then it writes them.
#[laravel::test]
async fn the_worker_waits_for_the_first_load_of_the_keys(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let answer = send_event(&app, &json!({"message": "Keys late", "platform": "python"})).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);

    // The next start cannot read the keys.
    app.exec("ALTER TABLE project_keys RENAME TO project_keys_moved").await;
    // The restart also sets the schema check on each tick, so the test does not wait 2 seconds.
    let app = app.with_settings(|s| s.schema_poll = Duration::ZERO).await;
    assert!(!app.state.keys().snapshot().is_loaded());
    assert_eq!(app.state.spool().pending(), 1);

    laravel.tick(WORKER_TICK).await.expect("the tick runs");
    assert_eq!(report(&app)["worker"]["status"], "waiting", "{}", report(&app));
    assert_eq!(app.state.spool().pending(), 1, "the worker dropped the spooled event");
    assert_eq!(
        report(&app)["events_dropped_total"]["no_project"],
        0,
        "{}",
        report(&app)
    );

    // The database is ready. The next check of the worker loads the keys and writes the event.
    app.exec("ALTER TABLE project_keys_moved RENAME TO project_keys").await;
    laravel.tick(WORKER_TICK).await.expect("the tick runs");

    assert!(app.state.keys().snapshot().is_loaded());
    assert_eq!(app.state.spool().pending(), 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
}

/// The check for events of an old version can fail. The worker writes no batch before the check
/// succeeds, because a batch moves the mark above the events of the old version, and no later start
/// can find them.
#[laravel::test]
async fn the_worker_waits_until_it_checked_for_events_of_an_old_version(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let first = json!({"message": "Before the return", "platform": "python"});
    assert_eq!(send_event(&app, &first).await.status, StatusCode::ACCEPTED);
    app.process().await;
    // The job ended, and then an old version stored the event: the mark does not have it.
    app.exec(
        "UPDATE search_backfill SET first_event_id = 0, end_event_id = 1, before_event_id = 1, \
         finished_at = CURRENT_TIMESTAMP, last_event_id = 0",
    )
    .await;
    let old = app.count("SELECT MAX(id) FROM events").await;
    // The check cannot open the job. A batch can still write its mark.
    match app.backend {
        Backend::Sqlite => {
            app.exec(
                "CREATE TRIGGER block_check BEFORE UPDATE OF first_event_id ON search_backfill \
                 BEGIN SELECT RAISE(ABORT, 'blocked'); END",
            )
            .await;
        }
        Backend::Postgres => {
            app.exec(
                "CREATE FUNCTION block_check() RETURNS trigger LANGUAGE plpgsql AS \
                 'BEGIN RAISE EXCEPTION ''blocked''; END'",
            )
            .await;
            app.exec(
                "CREATE TRIGGER block_check BEFORE UPDATE OF first_event_id ON search_backfill \
                 FOR EACH ROW EXECUTE FUNCTION block_check()",
            )
            .await;
        }
    }
    // The restart also sets the check on each tick, so the test does not wait 2 seconds.
    let app = app.with_settings(|s| s.schema_poll = Duration::ZERO).await;
    let second = json!({"message": "After the return", "platform": "python"});
    assert_eq!(send_event(&app, &second).await.status, StatusCode::ACCEPTED);

    laravel.tick(WORKER_TICK).await.expect("the tick runs");

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
    assert_eq!(app.state.spool().pending(), 1, "the event stays in the spool");
    assert_eq!(report(&app)["worker"]["status"], "waiting", "{}", report(&app));

    let drop = match app.backend {
        Backend::Sqlite => "DROP TRIGGER block_check",
        Backend::Postgres => "DROP TRIGGER block_check ON search_backfill",
    };
    app.exec(drop).await;
    laravel.tick(WORKER_TICK).await.expect("the tick runs");

    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
    // The job has the event of the old version again.
    let range = format!(
        "SELECT COUNT(*) FROM search_backfill WHERE finished_at IS NULL AND first_event_id <= {old} \
         AND end_event_id = {old} + 1"
    );
    assert_eq!(app.count(&range).await, 1);
}

/// Two processes on one spool folder write and delete the same segment files. The second start
/// must fail with a clear message.
#[laravel::test]
async fn a_second_ingest_on_the_same_spool_folder_does_not_start(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let clock: std::sync::Arc<dyn app::ingest::Clock> = std::sync::Arc::<app::ingest::FixedClock>::clone(&app.clock);
    match app::ingest::Ingest::start(&app.settings, clock).await {
        Ok(_) => panic!("a second ingest opened the spool folder"),
        Err(error) => {
            let text = error.to_string();
            assert!(matches!(error, app::ingest::StartError::SpoolLocked { .. }), "{text}");
            assert!(text.contains("another process uses the spool folder"), "{text}");
        }
    }
}
