//! The test ingest: the seed rows, a spool in a temporary folder, a fixed clock, and the ingest
//! service in the container of the test app. The requests go through the app, so they pass the
//! kernel, the global middleware and the routes.
//!
//! The test database is SQLite, or Postgres when `TEST_DATABASE_URL` is set. Each test runs in
//! a transaction that never commits, so the fixed ids of the seed rows do not collide.

#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app::actions::project_keys::digest;
use app::ingest::config::Settings;
use app::ingest::store::schema::EXPECTED_MIGRATION;
use app::ingest::{AppState, FixedClock, Ingest};
use axum::body::Body;
use axum::http::{HeaderMap, Request};
use chrono::{DateTime, Utc};
use http_body_util::BodyExt;
use ingest_core::grouping::{self, Version};
use ingest_core::model::Endpoint;
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{self, Batch};
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::testing::prelude::*;
use serde_json::Value;

/// The route of the ingest protocol v1.
pub const BATCH_URI: &str = "/api/ingest/v1/batch";
/// A server key of project 1. The database keeps only its digest.
pub const INGEST_KEY: &str = "mts_5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c";
/// A server key of project 2.
pub const OTHER_PROJECT_KEY: &str = "mts_0123456789abcdef0123456789abcdef";
/// A server key of project 1 that is not active.
pub const DISABLED_KEY: &str = "mts_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
/// The value of a Sentry key of v0.8.0 and older. Its row stays, but no route accepts it.
pub const OLD_SENTRY_KEY: &str = "5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c";
/// The value of a Rollbar token of v0.8.0 and older. Its row stays, but no route accepts it.
pub const OLD_ROLLBAR_TOKEN: &str = "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d";

pub const T0: &str = "2026-12-11T10:00:00Z";

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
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

pub struct TestApp {
    pub backend: Backend,
    pub app: Application,
    pub ingest: Arc<Ingest>,
    pub state: AppState,
    pub clock: Arc<FixedClock>,
    pub settings: Settings,
    dir: Arc<tempfile::TempDir>,
}

impl TestApp {
    /// Seeds the rows and puts a test ingest in the container of `app`.
    pub async fn new(app: &Application) -> TestApp {
        let backend = match db::default_connection().expect("a connection").driver() {
            Driver::Postgres => Backend::Postgres,
            _ => Backend::Sqlite,
        };
        seed(backend).await;
        let dir = Arc::new(tempfile::tempdir().expect("temp dir"));
        let clock = Arc::new(FixedClock::new(time(T0)));
        let mut settings = Settings::new(dir.path().join("spool"));
        settings.source_map_dir = dir.path().join("source-maps");
        // The clock of the test stays in one second, so the budget of one second is for the full test.
        settings.sign_budget = std::time::Duration::from_secs(3600);
        Self::open(app.clone(), backend, dir, clock, settings).await
    }

    /// The same test app as a vector, as the old tests looped over SQLite and Postgres. The
    /// backend is the one of the test database.
    pub async fn all(app: &Application) -> Vec<TestApp> {
        vec![TestApp::new(app).await]
    }

    async fn open(
        app: Application,
        backend: Backend,
        dir: Arc<tempfile::TempDir>,
        clock: Arc<FixedClock>,
        settings: Settings,
    ) -> TestApp {
        let ingest = Ingest::start(&settings, Arc::<FixedClock>::clone(&clock))
            .await
            .expect("start the ingest");
        let ingest = app.swap(ingest);
        TestApp {
            backend,
            state: ingest.state().clone(),
            ingest,
            clock,
            settings,
            app,
            dir,
        }
    }

    /// Stops the ingest with no clean shutdown, and starts a new one on the same database and
    /// spool folder.
    pub async fn restart(self) -> TestApp {
        self.with_settings(|_| {}).await
    }

    /// Starts the ingest again with other settings.
    pub async fn with_settings(self, change: impl FnOnce(&mut Settings)) -> TestApp {
        let mut settings = self.settings.clone();
        change(&mut settings);
        let TestApp {
            backend,
            app,
            clock,
            dir,
            ingest,
            state,
            ..
        } = self;
        // The old ingest holds the lock of the spool folder until the last handle drops. The
        // container keeps one handle, so a placeholder ingest on another folder replaces it
        // first.
        let placeholder = Settings::new(dir.path().join("placeholder-spool"));
        let placeholder = Ingest::start(&placeholder, Arc::<FixedClock>::clone(&clock))
            .await
            .expect("start the placeholder ingest");
        app.swap(placeholder);
        drop(state);
        drop(ingest);
        Self::open(app, backend, dir, clock, settings).await
    }

    pub fn spool_dir(&self) -> PathBuf {
        self.settings.spool_dir.clone()
    }

    /// The folder of the source maps of this test ingest.
    pub fn source_map_dir(&self) -> PathBuf {
        self.settings.source_map_dir.clone()
    }

    pub fn set_time(&self, text: &str) {
        self.clock.set(time(text));
    }

    /// Sends the request through the app.
    pub async fn send(&self, request: Request<Body>) -> Answer {
        self.send_from(request, None).await
    }

    /// Sends the request from a client address.
    pub async fn send_from(&self, request: Request<Body>, ip: Option<std::net::IpAddr>) -> Answer {
        let (parts, body) = request.into_parts();
        let ip = ip.or_else(|| {
            parts
                .extensions
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .map(|info| info.0.ip())
        });
        let bytes = body.collect().await.expect("the request body").to_bytes();
        let mut test = self.app.request(parts.method, parts.uri.to_string());
        for (name, value) in &parts.headers {
            test = test.header(name.as_str(), value.to_str().expect("an ASCII header"));
        }
        if let Some(ip) = ip {
            test = test.with_ip(ip);
        }
        let response = test.body(bytes).await;
        let text = response.text();
        Answer {
            status: response.status(),
            headers: response.headers().clone(),
            json: serde_json::from_str(&text).unwrap_or(Value::Null),
            text,
        }
    }

    /// Runs the worker until the spool is empty.
    pub async fn process(&mut self) -> usize {
        self.ingest.process().await.expect("the worker writes")
    }

    /// Loads the key cache again, as the 5-second check does.
    pub async fn reload(&self) {
        self.state.keys().reload().await.expect("reload the keys");
    }

    pub async fn exec(&self, sql: &str) {
        exec(sql).await;
    }

    /// One number. The query runs in a CAST to BIGINT, so an `integer` column of Postgres reads
    /// as `i64`.
    pub async fn count(&self, sql: &str) -> i64 {
        let sql = format!("SELECT CAST(({sql}) AS BIGINT)");
        db::default_connection()
            .expect("a connection")
            .query(AssertSqlSafe(sql.clone()))
            .scalar::<i64>()
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"))
            .unwrap_or_else(|| panic!("{sql}: no row"))
    }

    /// One text value. The SQL must return text (use CAST ... AS TEXT).
    pub async fn text(&self, sql: &str) -> Option<String> {
        db::default_connection()
            .expect("a connection")
            .query(AssertSqlSafe(sql.to_owned()))
            .scalar::<String>()
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"))
    }

    /// The stored payload of an event, as JSON.
    pub async fn payload(&self, event_id: &str) -> Value {
        let sql = format!("SELECT payload FROM events WHERE CAST(event_id AS TEXT) = '{event_id}'");
        let bytes: Vec<u8> = db::default_connection()
            .expect("a connection")
            .query(AssertSqlSafe(sql.clone()))
            .scalar::<Vec<u8>>()
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"))
            .unwrap_or_else(|| panic!("{sql}: no row"));
        Value::Object(app::support::event_payload::decode(&bytes).expect("a gzip event"))
    }
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
    pub text: String,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

pub async fn exec(sql: &str) {
    db::default_connection()
        .expect("a connection")
        .query(AssertSqlSafe(sql.to_owned()))
        .unprepared()
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

async fn seed(backend: Backend) {
    let at = "'2026-12-11 09:00:00'";
    let migrated = db::query!("SELECT COUNT(*) FROM migrations WHERE migration = {EXPECTED_MIGRATION}")
        .scalar::<i64>()
        .await
        .expect("read the migrations");
    assert_eq!(migrated, Some(1), "the test database has the expected migration");
    for sql in [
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
            (1, 1, 'Ingest key', 'rustybar', '{}', 'server', true, {at}, {at}),
            (4, 2, 'Ingest key', 'rustybar', '{}', 'server', true, {at}, {at}),
            (5, 1, 'Disabled key', 'rustybar', '{}', 'server', false, {at}, {at}),
            (6, 1, 'Default', 'sentry', '{OLD_SENTRY_KEY}', NULL, true, {at}, {at}),
            (7, 1, 'Server token', 'rollbar', '{OLD_ROLLBAR_TOKEN}', 'post_server_item', true, {at}, {at})",
            digest(INGEST_KEY).expect("a server key").as_str(),
            digest(OTHER_PROJECT_KEY).expect("a server key").as_str(),
            digest(DISABLED_KEY).expect("a server key").as_str(),
        ),
    ] {
        exec(&sql).await;
    }
    if backend == Backend::Postgres {
        for table in ["organizations", "projects", "project_keys"] {
            exec(&format!(
                "SELECT setval(pg_get_serial_sequence('{table}', 'id'), (SELECT MAX(id) FROM {table}))"
            ))
            .await;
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

/// The `data` of a v1 event item with an exception and one in-app frame. `event_id` is not a
/// field of the protocol: `send_event` moves it into the `id` of the item.
pub fn error_event(id: &str, ty: &str, function: &str, line: u64) -> Value {
    serde_json::json!({
        "event_id": id,
        "platform": "python",
        "level": "error",
        "environment": "production",
        "release": "shop@1.0.0",
        "exceptions": [{
            "type": ty,
            "message": format!("{ty} in {function}"),
            "frames": [
                {"file": "shop/views.py", "function": function, "line": line, "in_app": true},
                {"file": "django/core/handlers/base.py", "function": "get_response", "line": 197, "in_app": false}
            ]
        }],
        "tags": {"tenant": "acme"},
        "user": {"id": "42"}
    })
}

/// The two hashes of v0.9.2 for the event.
pub fn old_hashes(event: &Value) -> (String, Option<String>) {
    hashes_of(event, Version::One)
}

/// The two hashes of the event in a version of the rules.
fn hashes_of(event: &Value, version: Version) -> (String, Option<String>) {
    let received = Received {
        event_id: new_id(),
        received_at: time(T0),
        client_ip: None,
        user_agent: None,
        endpoint: Endpoint::Batch,
    };
    let batch = Batch {
        sdk: None,
        sent_at: None,
    };
    let normalized = mothtrap::normalize(event, &batch, &received).expect("a valid event");
    grouping::hashes(&normalized, version)
}

/// The SQL that gives an issue the hashes of v0.9.2 for the event.
pub fn old_hashes_sql(event: &Value, issue: i64) -> String {
    hashes_sql(event, issue, Version::One)
}

/// Gives the issue the hashes that a version of the rules makes from the event.
pub fn hashes_sql(event: &Value, issue: i64, version: Version) -> String {
    let (fingerprint, secondary) = hashes_of(event, version);
    let secondary = secondary.map_or_else(|| "NULL".to_owned(), |hash| format!("'{hash}'"));
    format!(
        "UPDATE issues SET fingerprint = '{fingerprint}', secondary_hash = {secondary}, grouping_version = {} WHERE id = {issue}",
        version.number()
    )
}

/// A random event id: a lowercase UUID v4 with hyphens, as the protocol v1 needs it.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A v1 batch of events. Each `event_id` of a `data` object becomes the `id` of its item.
pub fn batch(events: &[Value]) -> Vec<u8> {
    let items: Vec<Value> = events
        .iter()
        .map(|event| {
            let mut data = event.clone();
            let id = data.as_object_mut().and_then(|map| map.remove("event_id"));
            let mut item = serde_json::json!({"type": "event", "data": data});
            if let Some(id) = id {
                item["id"] = id;
            }
            item
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({"sdk": {"name": "mothtrap.test", "version": "1.0.0"}, "items": items}))
        .expect("a batch")
}

/// A request of a v1 batch with a server key.
pub fn batch_request(key: &str, events: &[Value]) -> Request<Body> {
    post_with(
        BATCH_URI,
        &[
            ("content-type", "application/json"),
            ("authorization", &format!("Bearer {key}")),
        ],
        batch(events),
    )
}

/// Sends one event to project 1 with the server key.
pub async fn send_event(app: &TestApp, event: &Value) -> Answer {
    app.send(batch_request(INGEST_KEY, std::slice::from_ref(event))).await
}
