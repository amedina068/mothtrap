//! The size of the SQLite WAL file, on one SQLite file in WAL mode, as in the container. Without a
//! limit, the WAL file kept the size of its largest transaction: 94 MiB after a prune of 100,000
//! events in the sizing benchmarks.
//!
//! The test app has no `refresh_database`, so each write commits, as in production. The test
//! makes its own SQLite file and runs the migrations.

use std::path::{Path, PathBuf};

use laravel::db;
use laravel::testing::prelude::*;

const MIB: u64 = 1024 * 1024;

/// The folder of one SQLite file, one for each test and each test process.
fn folder(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("{name}-{}", std::process::id()))
}

fn database_dir() -> PathBuf {
    folder("sqlite-wal")
}

fn file_sqlite_app() -> Application {
    app_in(&database_dir())
}

fn synchronous_app() -> Application {
    app_in(&folder("sqlite-synchronous"))
}

fn app_in(dir: &Path) -> Application {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", dir.join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(0)
}

#[laravel::test(app = file_sqlite_app)]
async fn the_prune_empties_the_wal_file(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();
    let wal = database_dir().join("database.sqlite-wal");

    // Each connection limits the WAL file that stays after a checkpoint to 64 MiB.
    let limit: Option<i64> = db::query!("PRAGMA journal_size_limit").scalar().await?;
    assert_eq!(limit, Some(64 * 1024 * 1024));

    // One large transaction makes a WAL file of about 24 MiB. The checkpoint after the commit
    // does not make the file smaller.
    db::query!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000) \
         INSERT INTO cache (key, value, expiration) SELECT 'wal-test-' || i, hex(randomblob(4000)), 0 FROM n"
    )
    .statement()
    .await?;
    db::query!("DELETE FROM cache WHERE key LIKE 'wal-test-%'")
        .statement()
        .await?;
    let before = size(&wal);
    assert!(before > 16 * MIB, "the WAL file has {before} bytes");

    app.command("events:prune").await.assert_successful();

    assert_eq!(size(&wal), 0, "the prune empties the WAL file");
    let _ = std::fs::remove_dir_all(database_dir());

    Ok(())
}

/// The ingest removes a batch from the spool after its commit, so the commit must be on the disk
/// then. `synchronous` is 2 (`FULL`) on each connection of the pool, also inside a transaction, as
/// the ingest writes a batch.
#[laravel::test(app = synchronous_app)]
async fn each_commit_goes_to_the_disk(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();

    let outside: Option<i64> = db::query!("PRAGMA synchronous").scalar().await?;
    assert_eq!(outside, Some(2));

    let inside: Option<i64> = db::transaction(async |_| db::query!("PRAGMA synchronous").scalar().await).await?;
    assert_eq!(inside, Some(2));

    Ok(())
}
