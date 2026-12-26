//! Two writers and one muted issue, on Postgres. Another writer counts events of the issue in an open
//! transaction. The worker must wait for it and count its events, so the issue comes back at the exact
//! count of its mute. SQLite has one writer, so the test does not run there.
//!
//! The test needs commits, so it has its own schema in the database of `TEST_DATABASE_URL`. It touches
//! no other table.

mod ingest_support;

use std::time::Duration;

use ingest_support::*;
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::testing::prelude::*;

const SCHEMA: &str = "mothtrap_mute_writers";

fn app_in_own_schema() -> Application {
    app::testing::configure_without_refresh()
        .with_config(|config, _| {
            let connections = &mut config.database.connections;
            if let Some(postgres) = connections.remove("pgsql") {
                let postgres = postgres.initialize("SET search_path TO mothtrap_mute_writers");
                connections.insert("pgsql".to_owned(), postgres);
            }
        })
        .create()
}

/// Another writer adds `count` events to issue 1. The worker gets one event while the transaction is
/// open, and the transaction commits when the worker waits for its lock.
async fn beside_a_writer_of(app: &mut TestApp, count: i64) -> laravel::Result<()> {
    let mut other = db::begin().await?;
    for sql in [
        format!("UPDATE issues SET times_seen = times_seen + {count} WHERE id = 1"),
        format!(
            "INSERT INTO issue_sampled_counts (issue_id, bucket, level, environment, count) \
             VALUES (1, '2026-12-11 10:00:00', 'error', 'other', {count})"
        ),
        format!(
            "UPDATE issue_hourly_counts SET count = count + {count} \
             WHERE issue_id = 1 AND hour = '2026-12-11 10:00:00'"
        ),
    ] {
        other.query(AssertSqlSafe(sql)).statement().await?;
    }
    let event = error_event(&new_id(), "KeyError", "poll", 10);
    assert_eq!(send_event(app, &event).await.status, StatusCode::ACCEPTED);

    let commit = async {
        let waits = "SELECT COUNT(*) FROM pg_stat_activity WHERE datname = current_database() \
                     AND wait_event_type = 'Lock' AND query LIKE '%issues%'";
        for _ in 0..600 {
            if db::default_connection()?.query(waits).scalar::<i64>().await? == Some(1) {
                return other.commit().await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the worker does not wait for the other writer");
    };
    let (_, committed) = tokio::join!(app.process(), commit);
    committed
}

#[laravel::test(app = app_in_own_schema)]
async fn a_mute_ends_at_its_count_with_two_writers(laravel: Application) -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if connection.driver() != Driver::Postgres {
        eprintln!("TEST_DATABASE_URL is not a Postgres URL. The test of two writers does not run.");
        return Ok(());
    }
    for statement in [
        format!("DROP SCHEMA IF EXISTS {SCHEMA} CASCADE"),
        format!("CREATE SCHEMA {SCHEMA}"),
    ] {
        connection.query(AssertSqlSafe(statement)).statement().await?;
    }
    let schema: Option<String> = connection
        .query("SELECT CAST(current_schema() AS TEXT)")
        .scalar()
        .await?;
    assert_eq!(
        schema.as_deref(),
        Some(SCHEMA),
        "the test must not write to another schema"
    );
    laravel.command("migrate --force").await.assert_successful();

    let mut app = TestApp::new(&laravel).await;
    app.set_time("2026-12-11T10:00:00Z");
    send_event(&app, &error_event(&new_id(), "KeyError", "poll", 10)).await;
    app.process().await;

    // Each mute ends at 100 events. The worker adds one event to the events of the other writer.
    for (condition, others, expected) in [
        ("events", 98, "muted"),
        ("events", 99, "unresolved"),
        ("worse", 98, "muted"),
        ("worse", 99, "unresolved"),
    ] {
        for sql in ["DELETE FROM issue_sampled_counts", "DELETE FROM events"] {
            app.exec(sql).await;
        }
        app.exec(&format!(
            "UPDATE issues SET status = 'muted', mute_condition = '{condition}', mute_target = 100, \
             mute_usual = 10, mute_baseline = times_seen, muted_at = '2026-12-11 10:00:00' WHERE id = 1"
        ))
        .await;

        Box::pin(beside_a_writer_of(&mut app, others)).await?;
        let status = app.text("SELECT CAST(status AS TEXT) FROM issues WHERE id = 1").await;
        assert_eq!(status.as_deref(), Some(expected), "{condition}: {others} + 1 events");
    }
    let signals = "SELECT COUNT(*) FROM issue_signals WHERE kind = 'regression'";
    assert_eq!(app.count(signals).await, 2);

    Ok(())
}
