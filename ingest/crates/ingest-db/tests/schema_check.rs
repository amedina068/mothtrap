//! The schema check against a real SQLite file, and against Postgres when the
//! TEST_PG_HOST variable is set (the CI and the local Postgres run set it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::time::{Duration, Instant};

use ingest_db::schema::{self, SchemaError};
use ingest_db::{Db, DbConfig};

const LARAVEL_SQLITE_MIGRATIONS_TABLE: &str = "create table \"migrations\" (\"id\" integer primary key autoincrement not null, \"migration\" varchar not null, \"batch\" integer not null)";
const LARAVEL_PG_MIGRATIONS_TABLE: &str = "create table \"migrations\" (\"id\" serial not null primary key, \"migration\" varchar(255) not null, \"batch\" integer not null)";

async fn sqlite_db() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("database.sqlite");
    std::fs::File::create(&path).expect("create the database file");
    let config = DbConfig::Sqlite {
        path: path.to_string_lossy().into_owned(),
    };
    let db = Db::connect(&config).await.expect("connect to SQLite");
    (dir, db)
}

async fn assert_schema_states(db: &Db, create_table: &str) {
    let result = schema::check(db, "2026_01_01_000000_example").await;
    assert!(
        matches!(result, Err(SchemaError::NoMigrationsTable)),
        "no table: {result:?}"
    );

    db.execute(create_table).await.expect("create migrations");
    db.execute("insert into migrations (migration, batch) values ('0001_01_01_000000_create_users_table', 1)")
        .await
        .expect("insert a migration");

    let result = schema::check(db, "2026_01_01_000000_example").await;
    match result {
        Err(SchemaError::MissingMigration { expected }) => {
            assert_eq!(expected, "2026_01_01_000000_example");
        }
        other => panic!("expected MissingMigration, got {other:?}"),
    }

    db.execute("insert into migrations (migration, batch) values ('2026_01_01_000000_example', 2)")
        .await
        .expect("insert the expected migration");

    schema::check(db, "2026_01_01_000000_example")
        .await
        .expect("the schema is ready");
}

#[tokio::test]
async fn sqlite_schema_check_reports_each_state() {
    let (_dir, db) = sqlite_db().await;
    assert_schema_states(&db, LARAVEL_SQLITE_MIGRATIONS_TABLE).await;
}

/// The ingest waits while a long migration runs. The check returns when
/// the expected row appears, and it reports the wait one time for each
/// `log_every`, not for each check.
#[tokio::test]
async fn sqlite_wait_returns_when_the_migration_appears() {
    let (_dir, db) = sqlite_db().await;
    db.execute(LARAVEL_SQLITE_MIGRATIONS_TABLE)
        .await
        .expect("create migrations");

    let writer = db.clone();
    let insert = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        writer
            .execute(
                "insert into migrations (migration, batch) values ('2026_01_01_000000_example', 2)",
            )
            .await
            .expect("insert the expected migration");
    });

    let started = Instant::now();
    let mut reports = Vec::new();
    tokio::time::timeout(
        Duration::from_secs(10),
        schema::wait(
            &db,
            "2026_01_01_000000_example",
            Duration::from_millis(100),
            Duration::from_secs(30),
            |error| reports.push(error.to_string()),
        ),
    )
    .await
    .expect("the wait ends when the migration appears");
    insert.await.expect("the insert task");

    assert!(started.elapsed() >= Duration::from_secs(2));
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(
        reports[0].contains("2026_01_01_000000_example"),
        "{reports:?}"
    );
}

#[tokio::test]
async fn sqlite_ping_answers() {
    let (_dir, db) = sqlite_db().await;
    db.ping().await.expect("ping");
    assert_eq!(db.driver(), "sqlite");
}

#[tokio::test]
async fn sqlite_connect_does_not_create_a_missing_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("missing.sqlite");
    let config = DbConfig::Sqlite {
        path: path.to_string_lossy().into_owned(),
    };

    assert!(Db::connect(&config).await.is_err());
    assert!(!path.exists());
}

#[test]
fn the_schema_error_tells_the_operator_what_to_do() {
    let message = SchemaError::MissingMigration {
        expected: "2026_01_01_000000_example".into(),
    }
    .to_string();

    assert!(message.contains("2026_01_01_000000_example"), "{message}");
    assert!(message.contains("php artisan migrate"), "{message}");
}

/// Runs only when TEST_PG_HOST is set. The test makes its own empty schema
/// and sets it as the search path, so it does not touch other tables.
#[tokio::test]
async fn postgres_schema_check_reports_each_state() {
    let Ok(host) = std::env::var("TEST_PG_HOST") else {
        eprintln!("TEST_PG_HOST is not set. The Postgres test does not run.");
        return;
    };
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
    let schema_name = format!("ingest_test_{}", std::process::id());
    let config = |search_path: &str| DbConfig::Postgres {
        host: host.clone(),
        port: env("TEST_PG_PORT", "5432").parse().expect("port"),
        database: env("TEST_PG_DATABASE", "rustybar_test"),
        username: env("TEST_PG_USERNAME", "postgres"),
        password: env("TEST_PG_PASSWORD", ""),
        search_path: search_path.into(),
    };

    let admin = Db::connect(&config("public"))
        .await
        .expect("connect to Postgres");
    assert_eq!(admin.driver(), "pgsql");
    admin
        .execute(&format!("drop schema if exists {schema_name} cascade"))
        .await
        .expect("drop schema");
    admin
        .execute(&format!("create schema {schema_name}"))
        .await
        .expect("create schema");

    let db = Db::connect(&config(&schema_name))
        .await
        .expect("connect with the test schema");
    assert_schema_states(&db, LARAVEL_PG_MIGRATIONS_TABLE).await;

    admin
        .execute(&format!("drop schema {schema_name} cascade"))
        .await
        .expect("drop schema");
}
