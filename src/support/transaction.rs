//! The write transactions of the app.
//!
//! SQLite has one writer. The framework starts a deferred transaction (`BEGIN`), so the first
//! read takes a read snapshot and the first write must then get the write lock. When the ingest
//! holds the write lock at that time, or committed after the read, SQLite refuses the write at
//! once with `SQLITE_BUSY` or `SQLITE_BUSY_SNAPSHOT`. SQLite uses the busy timeout only when a
//! transaction asks for the write lock before it reads anything.
//!
//! [`write`] takes the write lock with the first statement of the transaction, as
//! `BEGIN IMMEDIATE` does. The transaction then waits for the ingest, up to the busy timeout,
//! and its reads see the newest data. Postgres needs no lock statement.

use laravel::db::{self, Driver, Transaction};

/// How many times [`write`] runs a transaction that the database cancels for a lock or a
/// deadlock. Inside the transaction of a caller, the framework runs it one time.
pub const ATTEMPTS: u32 = 3;

/// Runs `callback` in a transaction that holds the SQLite write lock from its first statement.
/// The transaction runs again, up to [`ATTEMPTS`] times, when the database cancels it for a lock
/// or a deadlock. Keep the side effects that cannot run two times out of `callback`, or register
/// them with `db::after_commit`.
///
/// # Errors
///
/// Returns the error of `callback`, or the database error of the last attempt.
pub async fn write<T, F>(callback: F) -> laravel::Result<T>
where
    F: AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T> + Clone,
{
    db::transaction_with_attempts(ATTEMPTS, async move |tx| {
        take_write_lock(tx).await?;
        callback(tx).await
    })
    .await
}

/// Takes the SQLite write lock in `tx` now, with the busy timeout. On Postgres it does nothing.
/// Call it before the first statement of the transaction.
///
/// # Errors
///
/// Returns the database error when the lock is not free before the busy timeout.
pub async fn take_write_lock(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if db::default_connection()?.driver() == Driver::Postgres {
        return Ok(());
    }

    // A write statement that changes no row. It starts the write transaction of SQLite.
    db::query!(tx, "UPDATE issues SET id = id WHERE 1 = 0").update().await?;

    Ok(())
}
