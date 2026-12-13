//! The database layer of the rustybar ingest.
//!
//! Laravel owns the schema and every migration. This crate connects to the
//! same database as Laravel, with the same `DB_*` variables, and checks that
//! the schema has the migration that this binary expects.

pub mod config;
pub mod error;
pub mod schema;
pub mod sql;
pub mod store;

pub use config::{ConfigError, DbConfig};
pub use error::{Backend, ConnectError, RefusedReason, WriteError};
pub use store::{BatchResult, KeyRow, NewEvent, ProjectRow, Stamp, ThresholdRule};

use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{PgPool, SqlitePool};

/// The time that a query waits for a SQLite lock or a free connection. The
/// Laravel side uses the same SQLite busy timeout.
const WAIT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: u32 = 5;

/// A pool for one of the two supported databases.
#[derive(Clone, Debug)]
pub enum Db {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl Db {
    /// Opens the pool and makes the first connection, so a wrong setting
    /// fails at start. A missing SQLite file is an error: Laravel makes the
    /// file and the schema, not this binary.
    pub async fn connect(config: &DbConfig) -> Result<Self, ConnectError> {
        Self::open(config)
            .await
            .map_err(|source| ConnectError::Connect {
                driver: config.driver(),
                source,
            })
    }

    async fn open(config: &DbConfig) -> Result<Self, sqlx::Error> {
        match config {
            DbConfig::Sqlite { path } => {
                let options = SqliteConnectOptions::new()
                    .filename(path)
                    .create_if_missing(false)
                    .journal_mode(SqliteJournalMode::Wal)
                    .busy_timeout(WAIT)
                    .foreign_keys(true);
                let pool = SqlitePoolOptions::new()
                    .max_connections(MAX_CONNECTIONS)
                    .acquire_timeout(WAIT)
                    .connect_with(options)
                    .await?;
                Ok(Self::Sqlite(pool))
            }
            DbConfig::Postgres {
                host,
                port,
                database,
                username,
                password,
                search_path,
            } => {
                let options = PgConnectOptions::new()
                    .host(host)
                    .port(*port)
                    .database(database)
                    .username(username)
                    .password(password)
                    .application_name("rustybar-ingest")
                    .options([("search_path", search_path.as_str())]);
                let pool = PgPoolOptions::new()
                    .max_connections(MAX_CONNECTIONS)
                    .acquire_timeout(WAIT)
                    .connect_with(options)
                    .await?;
                Ok(Self::Postgres(pool))
            }
        }
    }

    /// The Laravel name of the driver: `sqlite` or `pgsql`.
    pub fn driver(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Postgres(_) => "pgsql",
        }
    }

    pub fn backend(&self) -> Backend {
        match self {
            Self::Sqlite(_) => Backend::Sqlite,
            Self::Postgres(_) => Backend::Postgres,
        }
    }

    /// Runs `SELECT 1`.
    pub async fn ping(&self) -> Result<(), sqlx::Error> {
        self.execute("SELECT 1").await
    }

    /// Runs SQL that returns no rows.
    pub async fn execute(&self, sql: &str) -> Result<(), sqlx::Error> {
        match self {
            Self::Sqlite(pool) => sqlx::raw_sql(sql).execute(pool).await.map(|_| ()),
            Self::Postgres(pool) => sqlx::raw_sql(sql).execute(pool).await.map(|_| ()),
        }
    }

    pub async fn close(&self) {
        match self {
            Self::Sqlite(pool) => pool.close().await,
            Self::Postgres(pool) => pool.close().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_connection_names_the_driver() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing.sqlite");
        let config = DbConfig::Sqlite {
            path: path.to_string_lossy().into_owned(),
        };

        let error = Db::connect(&config).await.unwrap_err();

        assert!(
            matches!(
                error,
                ConnectError::Connect {
                    driver: "sqlite",
                    ..
                }
            ),
            "{error:?}"
        );
        let text = error.to_string();
        assert!(
            text.contains("cannot connect to the sqlite database"),
            "{text}"
        );
        assert!(text.contains("Check the DB_* variables"), "{text}");
    }
}
