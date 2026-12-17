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
use serde_json::Value;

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

    let small = br#"{"message":"Waiting test","platform":"python"}"#.to_vec();
    let store = format!("/api/1/store/?sentry_key={SENTRY_KEY}");
    assert_eq!(
        app.send(post(&store, "application/json", small)).await.status,
        StatusCode::OK
    );
    let mut accepted = 1;

    // The spool is 1 MiB. Large events fill it, and then the ingest answers 429 with Retry-After.
    let large = format!(r#"{{"message":"{}","platform":"python"}}"#, "x".repeat(600_000));
    let refused = loop {
        let answer = app.send(post(&store, "application/json", large.clone())).await;
        if answer.status != StatusCode::OK {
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
    let event = br#"{"message":"No table","platform":"python"}"#.to_vec();
    let answer = app
        .send(post(
            &format!("/api/1/store/?sentry_key={SENTRY_KEY}"),
            "application/json",
            event,
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);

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
    let event = br#"{"message":"Keys late","platform":"python"}"#.to_vec();
    let answer = app
        .send(post(
            &format!("/api/1/store/?sentry_key={SENTRY_KEY}"),
            "application/json",
            event,
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK);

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
