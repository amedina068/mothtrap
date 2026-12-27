//! The index migration `2026_12_24_000200_index_the_slow_queries` on a database of an earlier
//! version that has rows.
//!
//! The test app has no `refresh_database`, so each statement commits, as in production. Postgres
//! needs this for `CREATE INDEX CONCURRENTLY`. On SQLite, the test makes its own file. On
//! Postgres, it makes its own schema in the test database.

mod support;

use std::path::PathBuf;

use app::models::Role;
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::testing::prelude::*;
use support::*;

const MIGRATION: &str = "2026_12_24_000200_index_the_slow_queries";

fn postgres_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|url| url.starts_with("postgres"))
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("index-migration-{}", std::process::id()))
}

fn schema() -> String {
    format!("index_migration_{}", std::process::id())
}

fn old_database_app() -> Application {
    // `DATABASE_URL` replaces the settings of the connection, so the URL has the search path.
    if let Some(url) = postgres_url() {
        let separator = if url.contains('?') { '&' } else { '?' };
        let url = format!("{url}{separator}options=-c%20search_path%3D{}", schema());

        return app::testing::configure_without_refresh()
            .with_env("DATABASE_URL", url.as_str())
            .create();
    }

    let folder = folder();
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", folder.join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

async fn run(sql: String) -> laravel::Result<()> {
    db::default_connection()?.query(AssertSqlSafe(sql)).statement().await?;

    Ok(())
}

async fn has_index(table: &str, index: &str) -> laravel::Result<bool> {
    db::default_connection()?.schema().has_index(table, index).await
}

#[laravel::test(app = old_database_app)]
async fn the_migration_changes_the_indexes_of_a_database_with_rows(app: Application) -> laravel::Result<()> {
    if postgres_url().is_some() {
        run(format!("CREATE SCHEMA IF NOT EXISTS {}", schema())).await?;
        // The test commits, so it must not write in the schema of the other tests.
        let current: Option<String> = db::query!("SELECT current_schema()::text").scalar().await?;
        assert_eq!(current, Some(schema()));
    }
    app.command("migrate --force").await.assert_successful();
    let is_sqlite = db::default_connection()?.driver() == Driver::Sqlite;

    // The indexes of the earlier version. One new index is there too, as after a run that stopped.
    for sql in [
        "CREATE INDEX events_project_id_user_id_index ON events (project_id, user_id)",
        "CREATE INDEX events_project_id_release_index ON events (project_id, release)",
        "CREATE INDEX events_project_id_environment_index ON events (project_id, environment)",
        "DROP INDEX events_project_id_release_received_at_index",
    ] {
        run(sql.to_owned()).await?;
    }
    if is_sqlite {
        run("CREATE INDEX event_tags_project_id_key_value_index ON event_tags (project_id, key, value)".to_owned())
            .await?;
    }
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .delete()
        .await?;
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue_id = create_issue(project.id, NewIssue::default()).await?;
    let (event, _) = create_event(issue_id, fixture("message-only")).await?;
    add_tag(event, "browser", "Firefox").await?;

    app.command("migrate --force").await.assert_successful();

    for index in [
        "events_project_id_user_id_issue_id_index",
        "events_project_id_release_received_at_index",
        "events_project_id_received_at_index",
        // A later migration replaces the index of the events of an issue on SQLite.
        if is_sqlite {
            "events_issue_id_received_at_client_index"
        } else {
            "events_issue_id_received_at_index"
        },
    ] {
        assert!(has_index("events", index).await?, "{index} is missing");
    }
    for index in [
        "events_project_id_user_id_index",
        "events_project_id_release_index",
        "events_project_id_environment_index",
    ] {
        assert!(!has_index("events", index).await?, "{index} stays");
    }
    // Postgres starts at the project tag index for a rare tag.
    assert_eq!(
        has_index("event_tags", "event_tags_project_id_key_value_index").await?,
        !is_sqlite
    );
    assert_eq!(count("events").await?, 1);
    assert_eq!(count("event_tags").await?, 1);
    let ran: Option<i64> = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {MIGRATION}")
        .scalar()
        .await?;
    assert_eq!(ran, Some(1));

    if postgres_url().is_some() {
        run(format!("DROP SCHEMA {} CASCADE", schema())).await?;
    } else {
        let _ = std::fs::remove_dir_all(folder());
    }

    Ok(())
}
