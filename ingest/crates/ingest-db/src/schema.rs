//! The schema check at start.
//!
//! Laravel owns every migration. The worker of the binary writes to the
//! database only when the Laravel `migrations` table has a row for
//! `EXPECTED_MIGRATION`. This keeps the two processes on one schema. While
//! the row is missing, for example during a long upgrade, the binary waits
//! (`wait`).

use std::time::Duration;

use tokio::time::Instant;

use crate::Db;

/// The name of the last Laravel migration that this binary needs. When a
/// migration changes a table that the ingest reads or writes, set this name
/// to that migration. The PHP test `IngestSchemaContractTest` checks that the
/// migration file exists.
pub const EXPECTED_MIGRATION: &str = "2026_12_14_000100_add_deleted_at_to_projects_table";

#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("The database has no migrations table. Run php artisan migrate.")]
    NoMigrationsTable,
    #[error(
        "The database schema is not ready. The migrations table has no row for {expected}. Run php artisan migrate. If the message stays after the migrations, the app and rustybar-ingest are from different releases."
    )]
    MissingMigration { expected: String },
    #[error("The schema check failed: {0}")]
    Database(#[from] sqlx::Error),
}

/// Checks the schema every `poll` until the `migrations` table has a row
/// for `expected`. It calls `waiting` with the reason at the first failed
/// check, and then at most one time for each `report_every`.
pub async fn wait(
    db: &Db,
    expected: &str,
    poll: Duration,
    report_every: Duration,
    mut waiting: impl FnMut(&SchemaError),
) {
    let mut reported: Option<Instant> = None;
    loop {
        match check(db, expected).await {
            Ok(()) => return,
            Err(error) => {
                if reported.is_none_or(|at| at.elapsed() >= report_every) {
                    waiting(&error);
                    reported = Some(Instant::now());
                }
            }
        }
        tokio::time::sleep(poll).await;
    }
}

/// Returns `Ok` when the `migrations` table has a row for `expected`.
pub async fn check(db: &Db, expected: &str) -> Result<(), SchemaError> {
    let has_table: i64 = match db {
        Db::Sqlite(pool) => {
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'migrations'",
            )
            .fetch_one(pool)
            .await?
        }
        Db::Postgres(pool) => {
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'migrations'",
            )
            .fetch_one(pool)
            .await?
        }
    };

    if has_table == 0 {
        return Err(SchemaError::NoMigrationsTable);
    }

    let rows: i64 = match db {
        Db::Sqlite(pool) => {
            sqlx::query_scalar("SELECT COUNT(*) FROM migrations WHERE migration = ?")
                .bind(expected)
                .fetch_one(pool)
                .await?
        }
        Db::Postgres(pool) => {
            sqlx::query_scalar("SELECT COUNT(*) FROM migrations WHERE migration = $1")
                .bind(expected)
                .fetch_one(pool)
                .await?
        }
    };

    if rows == 0 {
        return Err(SchemaError::MissingMigration {
            expected: expected.to_string(),
        });
    }

    Ok(())
}
