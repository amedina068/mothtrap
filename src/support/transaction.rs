//! The write transactions of the app.
//!
//! SQLite has one writer. The framework starts each transaction of SQLite with `BEGIN IMMEDIATE`, so
//! the transaction takes the write lock before it reads anything. It waits for the ingest, up to the
//! busy timeout, and its reads see the newest data. Do not start a transaction that only reads: it
//! stops the ingest until it ends.
//!
//! [`write`] also runs the transaction again when the database cancels it for a lock or a deadlock.

use laravel::db::{self, Transaction};

/// How many times [`write`] runs a transaction that the database cancels for a lock or a
/// deadlock. Inside the transaction of a caller, the framework runs it one time.
pub const ATTEMPTS: u32 = 3;

/// Runs `callback` in a transaction that holds the SQLite write lock from its start. The
/// transaction runs again, up to [`ATTEMPTS`] times, when the database cancels it for a lock or a
/// deadlock. Keep the side effects that cannot run two times out of `callback`, or register them
/// with `db::after_commit`.
///
/// # Errors
///
/// Returns the error of `callback`, or the database error of the last attempt.
pub async fn write<T, F>(callback: F) -> laravel::Result<T>
where
    F: AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T> + Clone,
{
    db::transaction_with_attempts(ATTEMPTS, callback).await
}
