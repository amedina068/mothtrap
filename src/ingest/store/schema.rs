//! The schema check of the worker.
//!
//! The app owns every migration, and `migrate` runs them before a deploy starts the server. The
//! worker writes to the database only when the `migrations` table has a row for
//! `EXPECTED_MIGRATION`, the last migration that changed a table that the ingest reads or writes.
//! While the row is missing, for example during a long upgrade, the routes still accept events
//! into the spool, and the worker waits.

use laravel::db::{self, Driver};

/// The name of the last migration that changed a table that the ingest reads or writes. When a
/// migration changes such a table, set this name to that migration. `tests/database.rs` checks
/// that the migration file exists.
pub const EXPECTED_MIGRATION: &str = "2026_12_15_000200_change_fatal_min_level_to_critical_in_alert_rules_table";

#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("the database has no migrations table (run the migrate command)")]
    NoMigrationsTable,
    #[error(
        "the database schema is not ready: the migrations table has no row for {expected} (run the migrate command)"
    )]
    MissingMigration { expected: String },
    /// `laravel::Error` is not a `std::error::Error`, so the message carries it.
    #[error("the schema check failed: {0}")]
    Database(laravel::Error),
}

/// Returns `Ok` when the `migrations` table has a row for `expected`.
pub async fn check(expected: &str) -> Result<(), SchemaError> {
    let connection = db::default_connection().map_err(SchemaError::Database)?;
    let sql = match connection.driver() {
        Driver::Postgres => {
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'migrations'"
        }
        _ => "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'migrations'",
    };
    let has_table: i64 = connection
        .query(sql)
        .scalar::<i64>()
        .await
        .map_err(SchemaError::Database)?
        .unwrap_or(0);
    if has_table == 0 {
        return Err(SchemaError::NoMigrationsTable);
    }

    let rows = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {expected}")
        .scalar::<i64>()
        .await
        .map_err(SchemaError::Database)?
        .unwrap_or(0);
    if rows == 0 {
        return Err(SchemaError::MissingMigration {
            expected: expected.to_owned(),
        });
    }

    Ok(())
}
