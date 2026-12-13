//! The HTTP server of the rustybar ingest.
//!
//! - `POST /api/{project_id}/envelope/` and `POST /api/{project_id}/store/`:
//!   the Sentry routes (`http::sentry`).
//! - `POST /api/1/item/`: the Rollbar route (`http::rollbar`).
//! - `GET /healthz`: the health of the database, the spool and the worker.
//!
//! A handler checks the key, decodes the body, applies the rate limits,
//! writes the event to the spool, and answers. The worker
//! (`pipeline::worker`) writes the spooled events to the database.
//!
//! A handler checks the key before it decodes the body. The decompression
//! and the parse run on the blocking threads, and a semaphore limits the
//! decodes that run at the same time (`AppState::decode`).

pub mod dead_letter;
pub mod http;
pub mod keys;
pub mod metrics;
pub mod pipeline;

/// The integration tests read the worker by this short path.
pub use pipeline::worker;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use ingest_db::Db;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, watch};

use crate::http::ratelimit::{FailureLimiter, RateLimiter};
use crate::http::{rollbar, sentry};
use crate::keys::KeyCache;
use crate::metrics::Metrics;
use crate::pipeline::spool::Spool;
use crate::pipeline::worker::Worker;

/// The address when RUSTYBAR_INGEST_ADDR is not set. NGINX in the Docker
/// image sends the ingest routes to this address.
pub const DEFAULT_ADDR: &str = "127.0.0.1:8081";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The spool folder when RUSTYBAR_SPOOL_DIR is not set.
pub const DEFAULT_SPOOL_DIR: &str = "/data/spool";
/// The spool limit in MiB when RUSTYBAR_SPOOL_MAX_MB is not set.
pub const DEFAULT_SPOOL_MAX_MB: u64 = 512;
/// The events of one database transaction.
pub const DEFAULT_BATCH_SIZE: usize = 500;
/// The events that a project accepts each minute when its key and the
/// project have no rate limit. RUSTYBAR_DEFAULT_RATE_LIMIT changes it.
pub const DEFAULT_RATE_LIMIT: i64 = 1000;
/// The part of the spool, in percent, that one project can fill.
/// RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT changes it.
pub const DEFAULT_SPOOL_PROJECT_MAX_PERCENT: u64 = 50;
/// The time that a request waits for a decode slot. Then it gets 429.
pub const DEFAULT_DECODE_WAIT: Duration = Duration::from_secs(1);
/// The time between two checks of the key cache.
pub const RELOAD_INTERVAL: Duration = Duration::from_secs(5);

/// The headers that the browser SDKs send. The preflight answer allows
/// them when the browser does not name its headers.
const ALLOW_HEADERS: &str = "x-sentry-auth, x-requested-with, x-forwarded-for, origin, referer, accept, content-type, content-encoding, authentication, authorization, sentry-trace, baggage, x-rollbar-access-token";
/// The headers that a browser SDK can read in an answer.
const EXPOSE_HEADERS: &str = "x-sentry-error, x-sentry-rate-limits, retry-after, x-rate-limit-limit, x-rate-limit-remaining, x-rate-limit-reset, x-rate-limit-remaining-seconds";

/// The source of the time. Tests use a fixed time.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// A clock that a test sets.
pub struct FixedClock(Mutex<DateTime<Utc>>);

impl FixedClock {
    pub fn new(time: DateTime<Utc>) -> Self {
        Self(Mutex::new(time))
    }

    pub fn set(&self, time: DateTime<Utc>) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = time;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The settings of the ingest, from the environment.
#[derive(Debug, Clone)]
pub struct Settings {
    pub spool_dir: PathBuf,
    pub spool_max_bytes: u64,
    pub batch_size: usize,
    /// The rate limit of a project when its key and the project have no
    /// limit. None means no limit.
    pub default_rate_limit: Option<i64>,
    /// The part of the spool, in percent, that one project can fill.
    pub spool_project_max_percent: u64,
    /// The decodes that can run at the same time: two for each CPU.
    pub decode_slots: usize,
    /// The time that a request waits for a decode slot.
    pub decode_wait: Duration,
}

impl Settings {
    pub fn new(spool_dir: impl Into<PathBuf>) -> Self {
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        Self {
            spool_dir: spool_dir.into(),
            spool_max_bytes: DEFAULT_SPOOL_MAX_MB * 1024 * 1024,
            batch_size: DEFAULT_BATCH_SIZE,
            default_rate_limit: Some(DEFAULT_RATE_LIMIT),
            spool_project_max_percent: DEFAULT_SPOOL_PROJECT_MAX_PERCENT,
            decode_slots: cpus * 2,
            decode_wait: DEFAULT_DECODE_WAIT,
        }
    }

    /// The share of the spool of one project, in bytes.
    pub fn spool_project_max_bytes(&self) -> u64 {
        (self
            .spool_max_bytes
            .saturating_mul(self.spool_project_max_percent)
            / 100)
            .max(1)
    }

    /// Reads RUSTYBAR_SPOOL_DIR, RUSTYBAR_SPOOL_MAX_MB,
    /// RUSTYBAR_INGEST_BATCH, RUSTYBAR_DEFAULT_RATE_LIMIT and
    /// RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT. An empty value is the same as no
    /// value.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name: &str| get(name).filter(|value| !value.is_empty());
        let mut settings =
            Settings::new(var("RUSTYBAR_SPOOL_DIR").unwrap_or_else(|| DEFAULT_SPOOL_DIR.into()));
        if let Some(value) = var("RUSTYBAR_SPOOL_MAX_MB") {
            let mb: u64 = value.parse().ok().filter(|mb| *mb > 0).ok_or_else(|| {
                format!(
                    "RUSTYBAR_SPOOL_MAX_MB is \"{value}\". Use a number of MiB that is more than 0, for example 512."
                )
            })?;
            settings.spool_max_bytes = mb * 1024 * 1024;
        }
        if let Some(value) = var("RUSTYBAR_INGEST_BATCH") {
            settings.batch_size = value.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
                format!(
                    "RUSTYBAR_INGEST_BATCH is \"{value}\". Use a number that is more than 0, for example 500."
                )
            })?;
        }
        if let Some(value) = var("RUSTYBAR_DEFAULT_RATE_LIMIT") {
            let limit: i64 = value.parse().ok().filter(|n| *n >= 0).ok_or_else(|| {
                format!(
                    "RUSTYBAR_DEFAULT_RATE_LIMIT is \"{value}\". Use the events of a project each minute, for example 1000. Use 0 for no default limit."
                )
            })?;
            settings.default_rate_limit = (limit > 0).then_some(limit);
        }
        if let Some(value) = var("RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT") {
            settings.spool_project_max_percent = value
                .parse()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or_else(|| {
                    format!(
                        "RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT is \"{value}\". Use a number from 1 to 100, for example 50."
                    )
                })?;
        }
        Ok(settings)
    }
}

/// Why `AppState::decode` did not run the work.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// No decode slot was free in time. The handler answers 429.
    Busy,
    /// The blocking task stopped with a panic.
    Failed,
}

struct Inner {
    db: Db,
    keys: KeyCache,
    limiter: RateLimiter,
    failures: FailureLimiter,
    default_rate_limit: Option<i64>,
    decode_slots: Arc<Semaphore>,
    decode_wait: Duration,
    spool: Spool,
    metrics: Metrics,
    clock: Arc<dyn Clock>,
}

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(
        "rustybar-ingest cannot open the spool folder {path}: {source}. Give the folder to the user of the process."
    )]
    Spool {
        path: String,
        source: std::io::Error,
    },
    #[error("rustybar-ingest cannot read the keys and the projects: {0}.")]
    Keys(#[from] sqlx::Error),
}

/// Opens the spool, loads the key cache, and makes the state and the
/// worker. The caller starts the worker and the background tasks.
pub async fn start(
    db: Db,
    settings: &Settings,
    clock: Arc<dyn Clock>,
) -> Result<(AppState, Worker), StartError> {
    let (spool, reader) = Spool::open(
        &settings.spool_dir,
        settings.spool_max_bytes,
        settings.spool_project_max_bytes(),
    )
    .map_err(|source| StartError::Spool {
        path: settings.spool_dir.display().to_string(),
        source,
    })?;
    let keys = KeyCache::load(db.clone()).await?;
    let state = AppState {
        inner: Arc::new(Inner {
            db,
            keys,
            limiter: RateLimiter::default(),
            failures: FailureLimiter::default(),
            default_rate_limit: settings.default_rate_limit,
            decode_slots: Arc::new(Semaphore::new(settings.decode_slots)),
            decode_wait: settings.decode_wait,
            spool,
            metrics: Metrics::default(),
            clock,
        }),
    };
    let worker = Worker::new(state.clone(), reader, settings.batch_size);
    Ok((state, worker))
}

impl AppState {
    pub fn db(&self) -> &Db {
        &self.inner.db
    }

    pub fn keys(&self) -> &KeyCache {
        &self.inner.keys
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.inner.limiter
    }

    pub fn spool(&self) -> &Spool {
        &self.inner.spool
    }

    /// The limiter of the requests with a key that is not valid.
    pub fn failures(&self) -> &FailureLimiter {
        &self.inner.failures
    }

    /// The project limit for the rate limiter. When the key and the project
    /// have no limit, it is the default of the ingest.
    pub fn project_limit(&self, key_limit: Option<i64>, project_limit: Option<i64>) -> Option<i64> {
        match (key_limit, project_limit) {
            (None, None) => self.inner.default_rate_limit,
            _ => project_limit,
        }
    }

    /// Runs the CPU work of a request (the decompression and the parse) on
    /// the blocking threads, so the HTTP threads stay free. A request waits
    /// at most `decode_wait` for one of the decode slots.
    pub async fn decode<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, DecodeError> {
        let slots = Arc::clone(&self.inner.decode_slots);
        let permit = tokio::time::timeout(self.inner.decode_wait, slots.acquire_owned())
            .await
            .map_err(|_| DecodeError::Busy)?
            .map_err(|_| DecodeError::Busy)?;
        tokio::task::spawn_blocking(move || {
            let result = work();
            drop(permit);
            result
        })
        .await
        .map_err(|_| DecodeError::Failed)
    }

    pub fn metrics(&self) -> &Metrics {
        &self.inner.metrics
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.inner.clock.now()
    }

    /// Checks the key cache every 5 seconds and writes `last_used_at`. It
    /// runs until `stop` changes to true.
    pub async fn run_background(self, mut stop: watch::Receiver<bool>) {
        let mut interval = tokio::time::interval(RELOAD_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {}
                _ = stop.changed() => {}
            }
            if *stop.borrow() {
                return;
            }
            match self.keys().refresh().await {
                Ok(true) => tracing::info!("The ingest loaded the changed keys and projects."),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%error, "The ingest cannot check the keys. It uses the keys that it has.")
                }
            }
            if let Err(error) = self.keys().flush_used(self.now()).await {
                tracing::warn!(%error, "The ingest cannot write last_used_at of the keys.");
            }
        }
    }
}

pub fn router(state: AppState) -> Router {
    let ingest = Router::new()
        .route("/api/{project_id}/envelope/", post(sentry::envelope))
        .route("/api/{project_id}/store/", post(sentry::store))
        .route("/api/1/item/", post(rollbar::item))
        .layer(middleware::from_fn(cors));

    Router::new()
        .merge(ingest)
        .route("/healthz", get(healthz))
        .fallback(not_found)
        .with_state(state)
}

/// Answers the CORS preflight, and adds the CORS headers to each answer of
/// the ingest routes.
async fn cors(request: Request, next: Next) -> Response {
    if request.method() == Method::OPTIONS {
        let allow = request
            .headers()
            .get("access-control-request-headers")
            .cloned()
            .unwrap_or(HeaderValue::from_static(ALLOW_HEADERS));
        let mut response = StatusCode::OK.into_response();
        let headers = response.headers_mut();
        headers.insert(
            "access-control-allow-methods",
            HeaderValue::from_static("POST, OPTIONS"),
        );
        headers.insert("access-control-allow-headers", allow);
        headers.insert("access-control-max-age", HeaderValue::from_static("3600"));
        add_cors(headers);
        return response;
    }
    let mut response = next.run(request).await;
    add_cors(response.headers_mut());
    response
}

fn add_cors(headers: &mut HeaderMap) {
    headers.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    headers.insert(
        "access-control-expose-headers",
        HeaderValue::from_static(EXPOSE_HEADERS),
    );
}

/// The IP address of the HTTP client. NGINX and Caddy add the address to
/// `X-Forwarded-For`. The ingest reads the list from the right and skips
/// the loopback addresses of the proxies in the container. A client cannot
/// fake the address, because a proxy appends the real address after the
/// value that the client sent.
pub fn client_ip(request: &Request) -> Option<String> {
    client_addr(request).map(|ip| ip.to_string())
}

fn client_addr(request: &Request) -> Option<IpAddr> {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let forwarded: Vec<IpAddr> = request
        .headers()
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    let trust_forwarded = peer.is_none_or(|ip| ip.is_loopback());
    let chain: Vec<IpAddr> = if trust_forwarded {
        forwarded.into_iter().chain(peer).collect()
    } else {
        peer.into_iter().collect()
    };
    chain
        .iter()
        .rev()
        .find(|ip| !ip.is_loopback())
        .or(chain.last())
        .copied()
}

/// Reads RUSTYBAR_INGEST_ADDR. An empty value is the same as no value.
pub fn listen_addr(value: Option<String>) -> Result<SocketAddr, String> {
    let value = value
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_ADDR.to_string());

    value.parse().map_err(|_| {
        format!(
            "RUSTYBAR_INGEST_ADDR is \"{value}\". Use an IP address and a port, for example {DEFAULT_ADDR}."
        )
    })
}

/// Returns 200 when the database answers and 503 when it does not. Laravel
/// reads this route for `/up`, and NGINX serves it as `/ingest/healthz`.
/// `docs/ingest-health.md` describes the JSON.
///
/// Only a client on the loopback gets the full JSON: the app on
/// 127.0.0.1:8081, with no proxy. Every other client, also a request
/// through NGINX from another host, gets only `status`.
async fn healthz(State(state): State<AppState>, request: Request) -> (StatusCode, Json<Value>) {
    let local = client_addr(&request).is_none_or(|ip| ip.is_loopback());
    let up = match state.db().ping().await {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "The database did not answer the health check.");
            false
        }
    };
    let (code, status) = if up {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "fail")
    };
    if !local {
        return (code, Json(json!({ "status": status })));
    }
    let ingest = state.metrics().report(&state.now(), state.spool());
    (
        code,
        Json(json!({
            "status": status,
            "version": VERSION,
            "database": { "driver": state.db().driver(), "status": status },
            "ingest": ingest,
        })),
    )
}

async fn not_found() -> (StatusCode, Json<Value>) {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn request(forwarded: Option<&str>, peer: Option<&str>) -> Request {
        let mut builder = Request::builder().uri("/");
        if let Some(value) = forwarded {
            builder = builder.header("x-forwarded-for", value);
        }
        let mut request = builder.body(Body::empty()).unwrap();
        if let Some(peer) = peer {
            request
                .extensions_mut()
                .insert(ConnectInfo::<SocketAddr>(peer.parse().unwrap()));
        }
        request
    }

    #[test]
    fn the_client_ip_skips_the_local_proxies() {
        // NGINX only: the client sent a fake value first.
        assert_eq!(
            client_ip(&request(
                Some("1.2.3.4, 203.0.113.9"),
                Some("127.0.0.1:5000")
            ))
            .as_deref(),
            Some("203.0.113.9")
        );
        // Caddy, then NGINX.
        assert_eq!(
            client_ip(&request(
                Some("203.0.113.9, 127.0.0.1"),
                Some("127.0.0.1:5000")
            ))
            .as_deref(),
            Some("203.0.113.9")
        );
        // A direct connection from another host ignores the header.
        assert_eq!(
            client_ip(&request(Some("1.2.3.4"), Some("198.51.100.2:5000"))).as_deref(),
            Some("198.51.100.2")
        );
        assert_eq!(
            client_ip(&request(None, Some("127.0.0.1:5000"))).as_deref(),
            Some("127.0.0.1")
        );
    }

    #[test]
    fn the_abuse_settings_read_the_environment() {
        let settings = Settings::from_lookup(|name| match name {
            "RUSTYBAR_DEFAULT_RATE_LIMIT" => Some("250".into()),
            "RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT" => Some("30".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(settings.default_rate_limit, Some(250));
        assert_eq!(settings.spool_project_max_percent, 30);

        let defaults = Settings::from_lookup(|_| None).unwrap();
        assert_eq!(defaults.default_rate_limit, Some(1000));
        assert_eq!(defaults.spool_project_max_percent, 50);
        assert!(defaults.decode_slots >= 2);

        // 0 turns the default rate limit off.
        let off = Settings::from_lookup(|name| {
            (name == "RUSTYBAR_DEFAULT_RATE_LIMIT").then(|| "0".into())
        })
        .unwrap();
        assert_eq!(off.default_rate_limit, None);

        for value in ["x", "-1"] {
            assert!(
                Settings::from_lookup(
                    |name| (name == "RUSTYBAR_DEFAULT_RATE_LIMIT").then(|| value.into())
                )
                .is_err(),
                "{value}"
            );
        }
        for value in ["0", "101", "x"] {
            assert!(
                Settings::from_lookup(
                    |name| (name == "RUSTYBAR_SPOOL_PROJECT_MAX_PERCENT").then(|| value.into())
                )
                .is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn the_settings_read_the_environment() {
        let settings = Settings::from_lookup(|name| match name {
            "RUSTYBAR_SPOOL_DIR" => Some("/tmp/spool".into()),
            "RUSTYBAR_SPOOL_MAX_MB" => Some("64".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(settings.spool_dir, PathBuf::from("/tmp/spool"));
        assert_eq!(settings.spool_max_bytes, 64 * 1024 * 1024);
        assert_eq!(settings.batch_size, DEFAULT_BATCH_SIZE);

        let defaults = Settings::from_lookup(|_| None).unwrap();
        assert_eq!(defaults.spool_dir, PathBuf::from(DEFAULT_SPOOL_DIR));
        assert_eq!(defaults.spool_max_bytes, 512 * 1024 * 1024);

        assert!(
            Settings::from_lookup(|name| (name == "RUSTYBAR_SPOOL_MAX_MB").then(|| "x".into()))
                .is_err()
        );
    }
}
