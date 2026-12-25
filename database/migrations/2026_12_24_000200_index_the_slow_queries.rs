//! Changes the indexes of `events` and `event_tags` for the queries that were slow with much data.
//!
//! - `events (project_id, user_id, issue_id)` replaces `(project_id, user_id)`. The ingest asks for
//!   each event of an issue if the issue saw the user before. With the old index, it read each
//!   event of the user.
//! - `events (project_id, release, received_at)` replaces `(project_id, release)`. The releases
//!   page reads the first and the last event of each release from the index only.
//! - `events (project_id, environment)` goes. No query reads it.
//! - `event_tags (project_id, key, value)` goes on SQLite only. SQLite used it for the tag filter
//!   of the issue list and read each tag row with that value for each issue. Postgres keeps it,
//!   because it starts at this index for a rare tag.
//!
//! The migration creates each new index before it removes an old one. On Postgres, each statement
//! runs `CONCURRENTLY`, so the ingest and the app can write while it runs. That needs no
//! transaction, so this migration runs on the connection and can start again from the beginning.
//! The ingest works with the old and the new indexes, so `EXPECTED_MIGRATION` does not change.
//!
//! The statements are SQL, not the schema builder. On SQLite, `Schema::alter` of the framework
//! reads each foreign key of the whole database after the change. That read takes long on a large
//! database, and the upgrade stops if it finds one old row with no parent.

use laravel::db::{AssertSqlSafe, Connection, Driver};

/// The name and the columns of each new index of `events`.
const CREATED: [(&str, &str); 2] = [
    (
        "events_project_id_user_id_issue_id_index",
        "project_id, user_id, issue_id",
    ),
    (
        "events_project_id_release_received_at_index",
        "project_id, \"release\", received_at",
    ),
];

/// The indexes that go on both databases.
const REMOVED: [&str; 3] = [
    "events_project_id_user_id_index",
    "events_project_id_release_index",
    "events_project_id_environment_index",
];

pub async fn migrate(db: &Connection) -> laravel::Result<()> {
    let postgres = db.driver() == Driver::Postgres;
    let concurrently = if postgres { "CONCURRENTLY " } else { "" };
    // The names and the columns come from the lists above, not from input.
    let run = async |sql: String| db.query(AssertSqlSafe(sql)).statement().await;
    let remove = async |name: &str| run(format!("DROP INDEX {concurrently}IF EXISTS {name}")).await;

    for (name, columns) in CREATED {
        // A run that failed can leave an index behind. Postgres marks such an index as invalid.
        remove(name).await?;
        run(format!("CREATE INDEX {concurrently}{name} ON events ({columns})")).await?;
    }

    for name in REMOVED {
        remove(name).await?;
    }

    if !postgres {
        remove("event_tags_project_id_key_value_index").await?;
    }

    Ok(())
}
