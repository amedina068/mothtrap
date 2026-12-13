//! The test app: a database with the Laravel schema
//! (`ingest/testdata/schema`), the seed rows, a spool in a temporary
//! folder, a fixed clock, and the router.
//!
//! `TestApp::all()` returns a SQLite app, and also a Postgres app when
//! TEST_PG_HOST is set. Each Postgres app has its own schema.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use chrono::{DateTime, Utc};
use http_body_util::BodyExt;
use ingest_db::schema::EXPECTED_MIGRATION;
use ingest_db::{Db, DbConfig};
use rustybar_ingest::pipeline::worker::Worker;
use rustybar_ingest::{AppState, FixedClock, Settings, router, start};
use serde_json::Value;
use tower::ServiceExt;

/// The Sentry key of project 1. The fixture DSN uses it.
pub const SENTRY_KEY: &str = "5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c";
/// A Sentry key of project 2.
pub const OTHER_PROJECT_KEY: &str = "0123456789abcdef0123456789abcdef";
/// A Sentry key of project 1 that is not active.
pub const DISABLED_KEY: &str = "ffffffffffffffffffffffffffffffff";
/// The Rollbar server token of project 1 (the pyrollbar fixture).
pub const ROLLBAR_SERVER: &str = "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d";
/// The Rollbar client token of project 1 (the rollbar.js fixture).
pub const ROLLBAR_CLIENT: &str = "8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a";
/// A Rollbar token of project 1 that is not active.
pub const ROLLBAR_DISABLED: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

pub const T0: &str = "2026-12-11T10:00:00Z";

static SCHEMA_COUNTER: AtomicU32 = AtomicU32::new(0);

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

pub fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(root().join("tests/fixtures").join(path)).expect("read a fixture")
}

pub fn time(text: &str) -> DateTime<Utc> {
    ingest_core::time::parse_text(text).expect("a time")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    Postgres,
}

/// Where the test database lives, so a restart can open it again.
#[derive(Clone)]
enum Location {
    Sqlite(String),
    Postgres(DbConfig),
}

pub struct TestApp {
    pub backend: Backend,
    pub state: AppState,
    pub worker: Worker,
    pub clock: Arc<FixedClock>,
    pub db: Db,
    pub settings: Settings,
    router: Router,
    location: Location,
    dir: Arc<tempfile::TempDir>,
}

impl TestApp {
    /// A SQLite app, and a Postgres app when TEST_PG_HOST is set.
    pub async fn all() -> Vec<TestApp> {
        let mut apps = vec![TestApp::sqlite().await];
        if let Some(app) = TestApp::postgres().await {
            apps.push(app);
        }
        apps
    }

    pub async fn sqlite() -> TestApp {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("database.sqlite");
        std::fs::File::create(&path).expect("create the database file");
        let path = path.to_string_lossy().into_owned();
        let db = Db::connect(&DbConfig::Sqlite { path: path.clone() })
            .await
            .expect("connect to SQLite");
        let schema = std::fs::read_to_string(root().join("ingest/testdata/schema/sqlite.sql"))
            .expect("read the SQLite schema");
        db.execute(&schema).await.expect("load the SQLite schema");
        seed(&db).await;
        Self::open(Backend::Sqlite, db, Location::Sqlite(path), Arc::new(dir)).await
    }

    pub async fn postgres() -> Option<TestApp> {
        let host = std::env::var("TEST_PG_HOST").ok()?;
        let env =
            |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
        let schema_name = format!(
            "ingest_t_{}_{}",
            std::process::id(),
            SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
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
        admin
            .execute(&format!(
                "DROP SCHEMA IF EXISTS {schema_name} CASCADE; CREATE SCHEMA {schema_name}"
            ))
            .await
            .expect("create the test schema");
        admin.close().await;

        let config = config(&schema_name);
        let db = Db::connect(&config)
            .await
            .expect("connect with the test schema");
        let schema = std::fs::read_to_string(root().join("ingest/testdata/schema/pgsql.sql"))
            .expect("read the Postgres schema");
        db.execute(&schema).await.expect("load the Postgres schema");
        seed(&db).await;
        let dir = tempfile::tempdir().expect("temp dir");
        Some(
            Self::open(
                Backend::Postgres,
                db,
                Location::Postgres(config),
                Arc::new(dir),
            )
            .await,
        )
    }

    async fn open(
        backend: Backend,
        db: Db,
        location: Location,
        dir: Arc<tempfile::TempDir>,
    ) -> TestApp {
        let clock = Arc::new(FixedClock::new(time(T0)));
        let settings = Settings::new(dir.path().join("spool"));
        Self::open_with(backend, db, location, dir, clock, settings).await
    }

    async fn open_with(
        backend: Backend,
        db: Db,
        location: Location,
        dir: Arc<tempfile::TempDir>,
        clock: Arc<FixedClock>,
        settings: Settings,
    ) -> TestApp {
        let (state, worker) = start(db.clone(), &settings, clock.clone())
            .await
            .expect("start the ingest");
        TestApp {
            backend,
            router: router(state.clone()),
            state,
            worker,
            clock,
            db,
            settings,
            location,
            dir,
        }
    }

    /// Stops the app with no clean shutdown, and starts a new one on the
    /// same database and spool folder.
    pub async fn restart(self) -> TestApp {
        let TestApp {
            backend,
            state,
            worker,
            clock,
            db,
            settings,
            router,
            location,
            dir,
        } = self;
        drop(router);
        drop(worker);
        drop(state);
        db.close().await;
        let db = match &location {
            Location::Sqlite(path) => Db::connect(&DbConfig::Sqlite { path: path.clone() }).await,
            Location::Postgres(config) => Db::connect(config).await,
        }
        .expect("connect again");
        Self::open_with(backend, db, location, dir, clock, settings).await
    }

    /// Opens the app again with other settings.
    pub async fn with_settings(self, change: impl FnOnce(&mut Settings)) -> TestApp {
        let mut settings = self.settings.clone();
        change(&mut settings);
        let TestApp {
            backend,
            clock,
            db,
            location,
            dir,
            ..
        } = self;
        Self::open_with(backend, db, location, dir, clock, settings).await
    }

    pub fn spool_dir(&self) -> PathBuf {
        self.settings.spool_dir.clone()
    }

    pub fn set_time(&self, text: &str) {
        self.clock.set(time(text));
    }

    pub async fn send(&self, request: Request<Body>) -> Answer {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("a response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("the body")
            .to_bytes();
        Answer {
            status,
            headers,
            json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// Runs the worker until the spool is empty.
    pub async fn process(&mut self) -> usize {
        self.worker
            .run_until_idle()
            .await
            .expect("the worker writes")
    }

    /// Loads the key cache again, as the 5-second check does.
    pub async fn reload(&self) {
        self.state.keys().reload().await.expect("reload the keys");
    }

    pub async fn exec(&self, sql: &str) {
        self.db
            .execute(sql)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }

    /// One number. The query runs in a CAST to BIGINT, so an `integer`
    /// column of Postgres reads as `i64`.
    pub async fn count(&self, sql: &str) -> i64 {
        let sql = format!("SELECT CAST(({sql}) AS BIGINT)");
        match &self.db {
            Db::Sqlite(pool) => sqlx::query_scalar(&sql).fetch_one(pool).await,
            Db::Postgres(pool) => sqlx::query_scalar(&sql).fetch_one(pool).await,
        }
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
    }

    /// One text value. The SQL must return text (use CAST ... AS TEXT).
    pub async fn text(&self, sql: &str) -> Option<String> {
        match &self.db {
            Db::Sqlite(pool) => sqlx::query_scalar(sql).fetch_one(pool).await,
            Db::Postgres(pool) => sqlx::query_scalar(sql).fetch_one(pool).await,
        }
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
    }

    /// The stored payload of an event, as JSON.
    pub async fn payload(&self, event_id: &str) -> Value {
        let sql = format!("SELECT payload FROM events WHERE CAST(event_id AS TEXT) = '{event_id}'");
        let bytes: Vec<u8> = match &self.db {
            Db::Sqlite(pool) => sqlx::query_scalar(&sql).fetch_one(pool).await,
            Db::Postgres(pool) => sqlx::query_scalar(&sql).fetch_one(pool).await,
        }
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
        let event = ingest_core::payload::decode(&bytes).expect("a gzip event");
        serde_json::to_value(event).expect("JSON")
    }
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

async fn seed(db: &Db) {
    let at = "'2026-12-11 09:00:00'";
    for sql in [
        format!("INSERT INTO migrations (migration, batch) VALUES ('{EXPECTED_MIGRATION}', 1)"),
        format!(
            "INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (1, 'Example', 'example', {at}, {at})"
        ),
        format!(
            "INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (1, 1, 'Shop', 'shop', {at}, {at})"
        ),
        format!(
            "INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (2, 1, 'Other', 'other', {at}, {at})"
        ),
        format!(
            "INSERT INTO project_keys (id, project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
            (1, 1, 'Default', 'sentry', '{SENTRY_KEY}', NULL, '1', {at}, {at}),
            (2, 1, 'Server', 'rollbar', '{ROLLBAR_SERVER}', 'post_server_item', '1', {at}, {at}),
            (3, 1, 'Client', 'rollbar', '{ROLLBAR_CLIENT}', 'post_client_item', '1', {at}, {at}),
            (4, 2, 'Default', 'sentry', '{OTHER_PROJECT_KEY}', NULL, '1', {at}, {at}),
            (5, 1, 'Old', 'sentry', '{DISABLED_KEY}', NULL, '0', {at}, {at}),
            (6, 1, 'Old token', 'rollbar', '{ROLLBAR_DISABLED}', 'post_server_item', '0', {at}, {at})"
        ),
    ] {
        db.execute(&sql)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }
    if let Db::Postgres(_) = db {
        for table in ["organizations", "projects", "project_keys"] {
            db.execute(&format!(
                "SELECT setval(pg_get_serial_sequence('{table}', 'id'), (SELECT MAX(id) FROM {table}))"
            ))
            .await
            .expect("move the sequence");
        }
    }
}

/// A request to an ingest route.
pub fn post(uri: &str, content_type: &str, body: impl Into<Body>) -> Request<Body> {
    Request::post(uri)
        .header("content-type", content_type)
        .body(body.into())
        .expect("a request")
}

pub fn post_with(uri: &str, headers: &[(&str, &str)], body: impl Into<Body>) -> Request<Body> {
    let mut builder = Request::post(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(body.into()).expect("a request")
}

/// An envelope with one event.
pub fn envelope(header: &Value, event: &Value) -> Vec<u8> {
    let event = serde_json::to_vec(event).unwrap();
    let mut body = serde_json::to_vec(header).unwrap();
    body.extend_from_slice(b"\n");
    body.extend_from_slice(
        format!("{{\"type\":\"event\",\"length\":{}}}\n", event.len()).as_bytes(),
    );
    body.extend_from_slice(&event);
    body.extend_from_slice(b"\n");
    body
}

/// A Sentry event with an exception and one in-app frame.
pub fn sentry_event(id: &str, ty: &str, function: &str, line: u64) -> Value {
    serde_json::json!({
        "event_id": id,
        "platform": "python",
        "level": "error",
        "environment": "production",
        "release": "shop@1.0.0",
        "exception": {"values": [{
            "type": ty,
            "value": format!("{ty} in {function}"),
            "stacktrace": {"frames": [
                {"filename": "django/core/handlers/base.py", "function": "get_response", "lineno": 197, "in_app": false},
                {"filename": "shop/views.py", "function": function, "lineno": line, "in_app": true}
            ]}
        }]},
        "tags": {"tenant": "acme"},
        "user": {"id": "42"}
    })
}

/// A random event id with no hyphens, as a Sentry SDK sends it.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Sends one Sentry event to project 1 with the default key.
pub async fn send_event(app: &TestApp, event: &Value) -> Answer {
    app.send(post(
        &format!("/api/1/store/?sentry_key={SENTRY_KEY}"),
        "application/json",
        serde_json::to_vec(event).unwrap(),
    ))
    .await
}
