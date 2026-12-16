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

/// The folder of the SQLite file, one for each test process.
fn database_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("sqlite-wal-{}", std::process::id()))
}

fn file_sqlite_app() -> Application {
    let dir = database_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the database folder");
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
