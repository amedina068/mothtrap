//! The event ingest: the route of the Mothtrap SDKs.
//!
//! - `POST /api/ingest/v1/batch`: the route of the ingest protocol v1 (`http::batch`,
//!   `docs/ingest-v1.md`).
//! - `GET /healthz`: the health of the database, the spool and the worker (`http::health`).
//!
//! A handler checks the key, decodes the body, applies the rate limits, writes the event to the
//! disk spool, and answers. The handler never writes to the database. It reads
//! the database only for a key that the cache does not have (`key_lookups`). The `ingest-worker` tick
//! (`pipeline::worker`) reads the spool and writes the events to the database in batches. The
//! `ingest-keys` tick reloads the key cache and writes `project_keys.last_used_at`. The
//! `ingest-counts` tick puts the repeats of the loops into the spool (`http::issue_limit`), and the
//! `ingest-losses` tick writes the counts of the lost events (`losses`).
//!
//! A handler checks the key before it decodes the body. The decompression and the parse run on
//! the blocking threads, and the slots limit the decodes that run at the same time, for the server
//! and for each project (`decode`). The normalization, the PII scrub and the grouping of the worker
//! also run on a blocking thread. `ingest-core` has that code.

pub mod config;
pub mod dead_letter;
pub mod decode;
pub mod http;
pub mod key_lookups;
pub mod keys;
pub mod losses;
pub mod metrics;
pub mod pipeline;
pub mod server_key_use;
pub mod source_maps;
pub mod store;

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::ingest::config::Settings;
use crate::ingest::decode::DecodeSlots;
use crate::ingest::http::issue_limit::{Held, IssueLimiter, Signature};
use crate::ingest::http::ratelimit::{FailureLimiter, RateLimiter};
use crate::ingest::http::sign_budget::SignBudget;
use crate::ingest::keys::KeyCache;
use crate::ingest::losses::Losses;
use crate::ingest::metrics::Metrics;
use crate::ingest::pipeline::spool::Spool;
use crate::ingest::pipeline::worker::{Runner, Worker, WorkerError};
use crate::ingest::server_key_use::ServerKeyUse;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The name of the tick that writes the spooled events to the database.
pub const WORKER_TICK: &str = "ingest-worker";
/// The name of the tick that reloads the key cache and writes `last_used_at`.
pub const KEYS_TICK: &str = "ingest-keys";
/// The name of the tick that puts the repeats of the loops into the spool.
pub const COUNTS_TICK: &str = "ingest-counts";
/// The name of the tick that writes the lost events. It is not a part of `ingest-counts`: this write
/// can wait for the database, and the repeats must not wait with it.
pub const LOSSES_TICK: &str = "ingest-losses";
/// The name of the tick that starts to wait for the stop signal of the process.
pub const STOP_TICK: &str = "ingest-stop";
/// The time between two runs of the worker tick. A run writes until the spool is empty.
pub const WORKER_INTERVAL: Duration = Duration::from_millis(50);
/// The time between two checks of the key cache.
pub const RELOAD_INTERVAL: Duration = Duration::from_secs(5);
/// The time between two writes of the counts in memory. A process that is killed loses at most the
/// counts of this time.
pub const COUNTS_INTERVAL: Duration = Duration::from_secs(2);
/// The time between two writes of the counts after the stop signal.
const STOP_INTERVAL: Duration = Duration::from_millis(500);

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
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = time;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Inner {
    keys: KeyCache,
    limiter: RateLimiter,
    issue_limiter: IssueLimiter,
    losses: Losses,
    failures: FailureLimiter,
    default_rate_limit: Option<i64>,
    browser_rate_limit: Option<i64>,
    server_key_use: ServerKeyUse,
    decode_slots: DecodeSlots,
    sign_budget: SignBudget,
    body_timeout: Duration,
    spool: Spool,
    metrics: Metrics,
    clock: Arc<dyn Clock>,
}

/// The shared state of the ingest routes and the worker. It is cheap to clone.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the ingest cannot open the spool folder {path} (give the folder to the user of the process)")]
    Spool {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// Another process has the lock of the spool folder.
    #[error(
        "another process uses the spool folder {path} (stop the other Mothtrap server, or give each server its own MOTHTRAP_SPOOL_DIR)"
    )]
    SpoolLocked { path: String },
}

impl AppState {
    pub fn keys(&self) -> &KeyCache {
        &self.inner.keys
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.inner.limiter
    }

    /// The limit for each issue at the door.
    pub fn issue_limiter(&self) -> &IssueLimiter {
        &self.inner.issue_limiter
    }

    /// The events that the ingest refused or dropped.
    pub fn losses(&self) -> &Losses {
        &self.inner.losses
    }

    pub fn spool(&self) -> &Spool {
        &self.inner.spool
    }

    /// The limiter of the requests with a key that is not valid.
    pub fn failures(&self) -> &FailureLimiter {
        &self.inner.failures
    }

    /// The limit of each client address of a browser key, in events each minute
    /// (`MOTHTRAP_BROWSER_RATE_LIMIT`). `None` means no limit.
    pub fn browser_rate_limit(&self) -> Option<i64> {
        self.inner.browser_rate_limit
    }

    /// The `server_key_in_browser` refusals of the v1 route, for the Keys page.
    pub fn server_key_use(&self) -> &ServerKeyUse {
        &self.inner.server_key_use
    }

    /// The project limit for the rate limiter. When the key and the project have no limit, it is
    /// the default of the ingest.
    pub fn project_limit(&self, key_limit: Option<i64>, project_limit: Option<i64>) -> Option<i64> {
        match (key_limit, project_limit) {
            (None, None) => self.inner.default_rate_limit,
            _ => project_limit,
        }
    }

    /// The slots of the CPU work of the requests.
    pub fn decode_slots(&self) -> &DecodeSlots {
        &self.inner.decode_slots
    }

    /// The budget of the signature work of each key.
    pub fn sign_budget(&self) -> &SignBudget {
        &self.inner.sign_budget
    }

    /// The time that a handler waits for one read of a request body.
    pub fn body_timeout(&self) -> Duration {
        self.inner.body_timeout
    }

    pub fn metrics(&self) -> &Metrics {
        &self.inner.metrics
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.inner.clock.now()
    }
}

/// The ingest service: the state of the routes, and the worker that writes the spool to the
/// database. The container builds one for each process, the first time a route or a tick asks
/// for it.
pub struct Ingest {
    state: AppState,
    runner: tokio::sync::Mutex<Runner>,
    watches_stop: AtomicBool,
    /// The temporary spool folder of a test app. It is removed with the service.
    _temp_dir: Option<tempfile::TempDir>,
}

impl Ingest {
    /// Opens the spool, loads the key cache, and makes the worker.
    ///
    /// When the key tables cannot be read, for example before the first `migrate`, the cache
    /// starts empty and the `ingest-keys` tick loads it later. Until then each key gets 403.
    pub async fn start(settings: &Settings, clock: Arc<dyn Clock>) -> Result<Self, StartError> {
        // The open reads each segment file of the backlog to count its records, so it runs on a
        // blocking thread.
        let (dir, max_bytes, project_max_bytes) = (
            settings.spool_dir.clone(),
            settings.spool_max_bytes,
            settings.spool_project_max_bytes(),
        );
        let opened = tokio::task::spawn_blocking(move || Spool::open(dir, max_bytes, project_max_bytes))
            .await
            .unwrap_or_else(|error| Err(std::io::Error::other(error)));
        let (spool, reader) = opened.map_err(|source| {
            let path = settings.spool_dir.display().to_string();
            if source.kind() == std::io::ErrorKind::WouldBlock {
                StartError::SpoolLocked { path }
            } else {
                StartError::Spool { path, source }
            }
        })?;
        let keys = KeyCache::new();
        if let Err(error) = keys.reload().await {
            tracing::warn!(%error, "The ingest cannot read the keys and the projects yet. It tries again every 5 seconds.");
        }
        // Before the worker writes: its first batch moves the mark of the newest event.
        if let Err(error) = store::reopen_backfill().await {
            tracing::warn!(%error, "The ingest cannot look for events of an old version. It does so at the next start.");
        }
        if spool.pending() > 0 {
            tracing::info!(
                pending = spool.pending(),
                "The spool has events from the last run. The worker writes them first."
            );
        }
        let state = AppState {
            inner: Arc::new(Inner {
                keys,
                limiter: RateLimiter::default(),
                issue_limiter: IssueLimiter::default(),
                losses: Losses::default(),
                failures: FailureLimiter::default(),
                default_rate_limit: settings.default_rate_limit,
                browser_rate_limit: settings.browser_rate_limit,
                server_key_use: ServerKeyUse::default(),
                decode_slots: DecodeSlots::new(settings.decode_slots, settings.decode_wait),
                sign_budget: SignBudget::new(settings.sign_budget),
                body_timeout: settings.body_timeout,
                spool,
                metrics: Metrics::default(),
                clock,
            }),
        };
        let maps = source_maps::SourceMaps::new(settings.source_map_dir.clone(), settings.source_map_cache_bytes);
        let worker = Worker::new(state.clone(), reader, settings.batch_size, maps);
        Ok(Self {
            state,
            runner: tokio::sync::Mutex::new(Runner::new(worker, settings.schema_poll)),
            watches_stop: AtomicBool::new(false),
            _temp_dir: None,
        })
    }

    /// The service of the container. A test app with no `MOTHTRAP_SPOOL_DIR` gets a temporary
    /// spool folder.
    #[expect(
        clippy::used_underscore_binding,
        reason = "the field only keeps the temporary spool folder until the ingest drops"
    )]
    pub async fn from_config(config: &laravel::config::Config) -> laravel::Result<Self> {
        let ingest_config = config.section::<config::IngestConfig>();
        let mut settings = ingest_config
            .settings(&config.app.base_path)
            .map_err(laravel::Error::msg)?;
        let mothtrap = config.section::<crate::config::mothtrap::Mothtrap>();
        settings.source_map_dir = mothtrap.source_map_path();
        settings.source_map_cache_bytes = mothtrap.source_map_cache_mb.saturating_mul(1024 * 1024);
        let temp_dir = if config.app.env == laravel::config::app::Environment::Testing && !ingest_config.has_spool_dir()
        {
            let dir = tempfile::tempdir()?;
            settings.spool_dir = dir.path().join("spool");
            Some(dir)
        } else {
            None
        };
        let mut ingest = Self::start(&settings, Arc::new(SystemClock)).await?;
        ingest._temp_dir = temp_dir;
        Ok(ingest)
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// The body of the `ingest-worker` tick: writes the spooled events until the spool is empty.
    /// After a database error, it waits before the next try (200 ms, doubling up to 10 s). While
    /// the schema is not ready, it checks the schema every 2 seconds.
    pub async fn run_worker(&self) {
        self.runner.lock().await.run().await;
    }

    /// Sets the time limit of one database write of the worker. The tests use it.
    pub async fn set_write_time_limit(&self, limit: Duration) {
        self.runner.lock().await.worker().set_write_time_limit(limit);
    }

    /// Writes the spooled events until the spool is empty, with no wait and no schema check.
    /// Returns the number of records. The tests use it. It also writes the counts in memory, as the
    /// `ingest-counts` and `ingest-losses` ticks do.
    pub async fn process(&self) -> Result<usize, WorkerError> {
        self.flush_counts().await;
        let count = self.runner.lock().await.worker().run_until_idle().await?;
        self.flush_losses().await;
        Ok(count)
    }

    /// Waits for the stop signal of the process in its own task. The first call starts the task.
    ///
    /// The framework waits for the open requests before it runs the ticks of the shutdown. When a
    /// request is open for longer than `SERVER_SHUTDOWN_TIMEOUT`, these ticks do not run, and the
    /// counts in memory are lost. So the task writes the counts at once, and each later event goes
    /// into the spool. The task writes again until the process ends, for the requests that were open.
    pub fn watch_stop(ingest: &Arc<Self>) {
        if ingest.watches_stop.swap(true, Ordering::SeqCst) {
            return;
        }
        let stop = match stop_signal() {
            Ok(stop) => stop,
            Err(error) => {
                tracing::warn!(%error, "The ingest cannot wait for the stop signal. It writes the counts only at the end of a clean stop.");
                return;
            }
        };
        let ingest = Arc::clone(ingest);
        laravel::task::spawn(async move {
            stop.await;
            ingest.state.issue_limiter().close();
            // Two loops: a write to the database can wait, and the repeats must not wait with it.
            let counts = async {
                loop {
                    ingest.flush_counts().await;
                    tokio::time::sleep(STOP_INTERVAL).await;
                }
            };
            let losses = async {
                loop {
                    ingest.flush_losses().await;
                    tokio::time::sleep(STOP_INTERVAL).await;
                }
            };
            tokio::join!(counts, losses)
        });
    }

    /// The body of the `ingest-counts` tick: puts each held record of the loops into the spool. The
    /// records of a project that the spool does not take stay in memory for the next run. It also
    /// runs at shutdown.
    pub async fn flush_counts(&self) {
        let limiter = self.state.issue_limiter();
        let mut projects: BTreeMap<i64, Vec<(Signature, Held)>> = BTreeMap::new();
        for (signature, held) in limiter.take_held() {
            projects
                .entry(held.meta.project_id)
                .or_default()
                .push((signature, held));
        }
        for (project_id, held) in projects {
            let records = held
                .iter()
                .map(|(_, held)| held.meta.record(&held.data))
                .collect::<serde_json::Result<Vec<_>>>();
            let written = match records {
                Ok(records) => self.state.spool().append(project_id, records).await,
                Err(error) => Err(std::io::Error::from(error).into()),
            };
            if let Err(error) = written {
                tracing::warn!(%error, project_id, "The spool does not take the counts of the repeated events. The ingest tries again.");
                limiter.restore(held);
            }
        }
    }

    /// The body of the `ingest-losses` tick: writes the counts of the lost events to the database. It
    /// also runs at shutdown.
    pub async fn flush_losses(&self) {
        if let Err(error) = self.state.losses().flush().await {
            tracing::warn!(%error, "The ingest cannot write the counts of the lost events. It tries again.");
        }
    }

    /// The body of the `ingest-keys` tick: loads the key cache again when a key, a project or a
    /// threshold rule changed, writes `last_used_at`, writes the last `server_key_in_browser`
    /// refusal of each key to the app cache.
    pub async fn refresh_keys(&self) {
        let state = &self.state;
        match state.keys().refresh().await {
            Ok(true) => tracing::info!("The ingest loaded the changed keys and projects."),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, "The ingest cannot check the keys. It uses the keys that it has.");
            }
        }
        if let Err(error) = state.keys().flush_used(state.now()).await {
            tracing::warn!(%error, "The ingest cannot write last_used_at of the keys.");
        }
        if let Err(error) = state.server_key_use().flush(state.now()).await {
            tracing::warn!(%error, "The ingest cannot write the server keys that a browser page used.");
        }
    }
}

/// Registers the handlers of the signals that stop the server, and returns the wait for the first
/// signal.
#[cfg(unix)]
fn stop_signal() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};

    let (mut terminate, mut interrupt, mut quit) = (
        signal(SignalKind::terminate())?,
        signal(SignalKind::interrupt())?,
        signal(SignalKind::quit())?,
    );
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
            _ = quit.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn stop_signal() -> std::io::Result<impl Future<Output = ()>> {
    Ok(async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    })
}

/// The IP address of the client as text, or `None` when the server does not know it. The kernel
/// reads `X-Forwarded-For` only from a trusted proxy (`src/app.rs` trusts the loopback), and
/// takes the last address that is not a proxy.
pub fn client_ip(ip: IpAddr) -> Option<String> {
    (!ip.is_unspecified()).then(|| ip.to_string())
}
