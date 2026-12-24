//! Two writers and one issue from before the grouping rules of today, on Postgres. Another writer holds
//! the row in an open transaction, and the worker must wait for it and lose no event. SQLite has one
//! writer, so the test does not run there.
//!
//! The test needs commits, so it has its own schema in the database of `TEST_DATABASE_URL`. It touches
//! no other table.

mod ingest_support;

use std::time::Duration;

use ingest_support::*;
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::testing::prelude::*;
use serde_json::Value;

const SCHEMA: &str = "mothtrap_two_writers";

fn app_in_own_schema() -> Application {
    app::testing::configure_without_refresh()
        .with_config(|config, _| {
            let connections = &mut config.database.connections;
            if let Some(postgres) = connections.remove("pgsql") {
                let postgres = postgres.initialize("SET search_path TO mothtrap_two_writers");
                connections.insert("pgsql".to_owned(), postgres);
            }
        })
        .create()
}

fn event(function: &str) -> Value {
    error_event(&new_id(), "KeyError", function, 10)
}

/// Runs `sql` in a transaction of another writer. The worker gets the event while the transaction is
/// open, and the transaction commits when the worker waits for its lock.
async fn while_another_writer_holds(app: &mut TestApp, sql: &str, event: &Value) -> laravel::Result<()> {
    let mut other = db::begin().await?;
    other.query(AssertSqlSafe(sql.to_owned())).statement().await?;
    assert_eq!(send_event(app, event).await.status, StatusCode::ACCEPTED);

    let commit = async {
        let waits = "SELECT COUNT(*) FROM pg_stat_activity WHERE datname = current_database() \
                     AND wait_event_type = 'Lock' AND query LIKE 'UPDATE issues SET fingerprint%'";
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
async fn the_worker_waits_for_another_writer_and_loses_no_event(laravel: Application) -> laravel::Result<()> {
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
    let (first, second) = (event("first"), event("second"));
    for event in [&first, &second] {
        send_event(&app, event).await;
        app.process().await;
    }
    let today = app
        .text("SELECT CAST(fingerprint AS TEXT) FROM issues WHERE id = 2")
        .await;
    let today = today.expect("the hash of the second error");
    app.exec(&old_hashes_sql(&first, 1)).await;
    app.exec(&old_hashes_sql(&second, 2)).await;
    let mut app = app.restart().await;

    // The other writer gives the old issue to another cause, so the event makes a new issue.
    let taken = format!(
        "UPDATE issues SET fingerprint = '{}', secondary_hash = NULL, grouping_version = 2 WHERE id = 1",
        "a".repeat(64)
    );
    Box::pin(while_another_writer_holds(&mut app, &taken, &event("first"))).await?;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 3);
    assert_eq!(app.count("SELECT times_seen FROM issues WHERE id = 1").await, 1);

    // The other writer makes an issue with the hash of the event, so the event goes there.
    let made = format!(
        "INSERT INTO issues (id, project_id, fingerprint, grouping_version, title, level, status, is_regression, \
         first_seen, last_seen, times_seen, users_seen, created_at, updated_at) \
         SELECT 99, project_id, '{today}', 2, title, level, status, is_regression, first_seen, last_seen, 5, \
         users_seen, created_at, updated_at FROM issues WHERE id = 2"
    );
    Box::pin(while_another_writer_holds(&mut app, &made, &event("second"))).await?;
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 4);
    assert_eq!(app.count("SELECT times_seen FROM issues WHERE id = 99").await, 6);
    let old = "SELECT COUNT(*) FROM issues WHERE id = 2 AND times_seen = 1 AND grouping_version = 1";
    assert_eq!(app.count(old).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 4);

    Ok(())
}
