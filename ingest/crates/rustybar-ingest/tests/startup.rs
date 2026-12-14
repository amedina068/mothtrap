//! The binary stops with a clear message when a setting is wrong, and it
//! waits when the schema is not ready.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_rustybar-ingest");

fn run(vars: &[(&str, &str)]) -> Output {
    let mut command = Command::new(BIN);
    command
        .env_clear()
        .env("RUSTYBAR_INGEST_ADDR", "127.0.0.1:0");
    for (name, value) in vars {
        command.env(name, value);
    }
    command.output().expect("run the binary")
}

fn sqlite_file(sql: &[&str]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("database.sqlite");
    std::fs::File::create(&path).expect("create the database file");
    let path = path.to_string_lossy().into_owned();
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let db = ingest_db::Db::connect(&ingest_db::DbConfig::Sqlite { path: path.clone() })
            .await
            .expect("connect");
        for statement in sql {
            db.execute(statement).await.expect("sql");
        }
        db.close().await;
    });
    (dir, path)
}

const SENTRY_KEY: &str = "5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c";

/// Kills the binary at the end of a test, also after a failed assert.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port()
}

/// Sends one HTTP/1.1 request and returns the status, the headers and the
/// body.
fn http(port: u16, method: &str, path: &str, body: &[u8]) -> Option<(u16, String, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(body).ok()?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).ok()?;
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let (headers, body) = answer.split_once("\r\n\r\n")?;
    let status = headers.split(' ').nth(1)?.parse().ok()?;
    Some((status, headers.to_lowercase(), body.to_string()))
}

fn health(port: u16) -> Option<Value> {
    let (_, _, body) = http(port, "GET", "/healthz", b"")?;
    serde_json::from_str(&body).ok()
}

/// Calls `check` every 100 ms until it returns a value, for at most
/// `seconds`.
fn eventually<T>(seconds: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < until, "no result in {seconds} seconds");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn sql(path: &str, statement: &str) -> i64 {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(async {
        let db = ingest_db::Db::connect(&ingest_db::DbConfig::Sqlite { path: path.into() })
            .await
            .expect("connect");
        let ingest_db::Db::Sqlite(pool) = &db else {
            unreachable!()
        };
        let value = sqlx::query_scalar(statement)
            .fetch_optional(pool)
            .await
            .expect("sql")
            .unwrap_or(0);
        db.close().await;
        value
    })
}

/// During an upgrade, the migrations table has no row for the expected
/// migration. The binary does not exit. The HTTP side writes the events to
/// the spool, a full spool answers 429, and the worker writes the events
/// when the row appears.
#[test]
fn it_waits_for_the_schema_and_keeps_the_events() {
    let schema = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/schema/sqlite.sql"),
    )
    .expect("read the SQLite schema");
    let at = "'2026-12-11 09:00:00'";
    let (dir, path) = sqlite_file(&[
        &schema,
        &format!(
            "INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (1, 'Example', 'example', {at}, {at})"
        ),
        &format!(
            "INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (1, 1, 'Shop', 'shop', {at}, {at})"
        ),
        &format!(
            "INSERT INTO project_keys (id, project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES (1, 1, 'Default', 'sentry', '{SENTRY_KEY}', NULL, '1', {at}, {at})"
        ),
    ]);
    let port = free_port();
    let log_path = dir.path().join("ingest.log");
    let mut ingest = Running(
        Command::new(BIN)
            .env_clear()
            .env("RUSTYBAR_INGEST_ADDR", format!("127.0.0.1:{port}"))
            .env("DB_CONNECTION", "sqlite")
            .env("DB_DATABASE", &path)
            .env("RUSTYBAR_SPOOL_DIR", dir.path().join("spool"))
            .env("RUSTYBAR_SPOOL_MAX_MB", "1")
            .env("RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT", "100")
            .stderr(File::create(&log_path).expect("log file"))
            .spawn()
            .expect("start the binary"),
    );

    let report = eventually(10, || health(port));
    assert_eq!(report["status"], "ok", "{report}");
    assert_eq!(report["ingest"]["worker"]["status"], "waiting", "{report}");

    let store = format!("/api/1/store/?sentry_key={SENTRY_KEY}");
    let small = br#"{"message":"Waiting test","platform":"python"}"#;
    assert_eq!(http(port, "POST", &store, small).expect("answer").0, 200);
    let mut accepted = 1;

    // The spool is 1 MiB. Large events fill it, and then the ingest
    // answers 429 with Retry-After. No event is lost without an answer.
    let large = format!(
        r#"{{"message":"{}","platform":"python"}}"#,
        "x".repeat(600_000)
    );
    let (status, headers, _) = eventually(5, || {
        let answer = http(port, "POST", &store, large.as_bytes()).expect("answer");
        if answer.0 == 200 {
            accepted += 1;
            return None;
        }
        Some(answer)
    });
    assert_eq!(status, 429);
    assert!(headers.contains("retry-after:"), "{headers}");
    let report = health(port).expect("health");
    assert_eq!(report["ingest"]["spool"]["full"], true, "{report}");
    assert_eq!(
        report["ingest"]["spool"]["pending_events"], accepted,
        "{report}"
    );
    assert_eq!(report["ingest"]["totals"]["rate_limited"], 1, "{report}");
    assert!(
        ingest.0.try_wait().expect("status").is_none(),
        "the binary exited"
    );

    sql(
        &path,
        &format!(
            "INSERT INTO migrations (migration, batch) VALUES ('{}', 2) RETURNING id",
            ingest_db::schema::EXPECTED_MIGRATION
        ),
    );
    let report = eventually(20, || {
        let report = health(port)?;
        (report["ingest"]["worker"]["status"] == "running"
            && report["ingest"]["spool"]["pending_events"] == 0)
            .then_some(report)
    });
    assert_eq!(
        report["ingest"]["totals"]["processed"], accepted,
        "{report}"
    );
    assert_eq!(sql(&path, "SELECT COUNT(*) FROM events"), accepted);
    assert!(
        ingest.0.try_wait().expect("status").is_none(),
        "the binary exited"
    );

    let log = std::fs::read_to_string(&log_path).expect("read the log");
    assert_eq!(log.matches("waiting for the schema").count(), 1, "{log}");
}

/// An empty database has no tables. The binary waits for the migrations.
#[test]
fn it_waits_when_the_database_has_no_migrations_table() {
    let (dir, path) = sqlite_file(&[]);
    let log_path = dir.path().join("ingest.log");
    let mut ingest = Running(
        Command::new(BIN)
            .env_clear()
            .env("RUSTYBAR_INGEST_ADDR", "127.0.0.1:0")
            .env("DB_DATABASE", &path)
            .env("RUSTYBAR_SPOOL_DIR", dir.path().join("spool"))
            .stderr(File::create(&log_path).expect("log file"))
            .spawn()
            .expect("start the binary"),
    );
    std::thread::sleep(Duration::from_secs(3));
    assert!(ingest.0.try_wait().expect("status").is_none());
    let log = std::fs::read_to_string(&log_path).expect("read the log");
    assert!(
        log.contains("waiting for the schema. The database has no migrations table"),
        "{log}"
    );
}

#[test]
fn it_stops_when_the_driver_is_not_supported() {
    let output = run(&[("DB_CONNECTION", "mysql")]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("mysql"), "{stderr}");
}

#[test]
fn it_stops_when_the_sqlite_file_is_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("missing.sqlite");

    let output = run(&[("DB_DATABASE", &path.to_string_lossy())]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("cannot connect"), "{stderr}");
}
