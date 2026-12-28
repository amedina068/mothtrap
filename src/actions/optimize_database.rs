//! Keeps the statistics of the SQLite query planner up to date. With no statistics, SQLite takes
//! each index value as equally frequent, so it can pick an index that reads much more rows.
//! Postgres collects its statistics itself (autovacuum), so this does nothing there.

use laravel::db::{self, Driver};

use crate::support::transaction;

/// `PRAGMA optimize` with the flags `0x10012`:
///
/// - `0x10000`: check each table, not only the tables that this connection read.
/// - `0x02`: run `ANALYZE` on a table that has no statistics or that changed much in size.
/// - `0x10`: limit the rows that `ANALYZE` reads. With 500,000 events, the job used 0.8 s of
///   processor time with the limit and 7.9 s with no limit. SQLite has one writer, so the ingest
///   waits while `ANALYZE` runs.
///
/// SQLite takes the write lock at the start of the pragma only when two or more tables can need
/// statistics. With one such table, the pragma reads first, and SQLite answers `database is locked`
/// at once when another connection writes. That rule is inside SQLite, so the job takes the lock
/// first, with [`transaction::write`].
pub async fn optimize_database() -> laravel::Result<()> {
    if db::default_connection()?.driver() != Driver::Sqlite {
        return Ok(());
    }

    transaction::write(async |_| db::query!("PRAGMA optimize=0x10012").statement().await.map(|_| ())).await
}
