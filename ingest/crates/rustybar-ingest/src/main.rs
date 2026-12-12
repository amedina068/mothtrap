//! The rustybar-ingest binary.
//!
//! At start, the binary reads the `DB_*` variables and connects to the
//! database. If a step fails, it writes one clear line to stderr and exits.
//! The exit code is 2 for a wrong setting and 1 for other errors.
//!
//! When the schema is not ready (a migration runs), the binary does not
//! exit. The HTTP side writes the events to the spool, and the worker waits
//! for the schema. An empty database has no tables for the keys, so then
//! the binary waits for the schema before it listens.

use std::io::IsTerminal;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ingest_db::schema::{self, EXPECTED_MIGRATION, SchemaError};
use ingest_db::{Db, DbConfig};
use rustybar_ingest::worker::Worker;
use rustybar_ingest::{AppState, Settings, StartError, SystemClock, listen_addr, router, start};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const BAD_SETTING: u8 = 2;
const FAILED: u8 = 1;
/// The time between two schema checks while the binary waits.
const SCHEMA_POLL: Duration = Duration::from_secs(2);
/// The binary logs the wait one time in this time.
const SCHEMA_REPORT_EVERY: Duration = Duration::from_secs(30);

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_target(false)
        .with_env_filter(
            EnvFilter::try_from_env("RUSTYBAR_INGEST_LOG")
                .unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            tracing::error!("{message}");
            ExitCode::from(code)
        }
    }
}

async fn run() -> Result<(), (u8, String)> {
    let config = DbConfig::from_env().map_err(|error| (BAD_SETTING, error.to_string()))?;
    let addr = listen_addr(std::env::var("RUSTYBAR_INGEST_ADDR").ok())
        .map_err(|message| (BAD_SETTING, message))?;
    let settings = Settings::from_lookup(|name| std::env::var(name).ok())
        .map_err(|message| (BAD_SETTING, message))?;

    let db = Db::connect(&config).await.map_err(|error| {
        (
            FAILED,
            format!(
                "rustybar-ingest cannot connect to the {} database: {error}. Check the DB_* variables.",
                config.driver()
            ),
        )
    })?;

    let mut schema_ready = match schema::check(&db, EXPECTED_MIGRATION).await {
        Ok(()) => true,
        Err(error @ SchemaError::Database(_)) => return Err((FAILED, error.to_string())),
        Err(_) => false,
    };

    let (state, worker) = match start(db.clone(), &settings, Arc::new(SystemClock)).await {
        Ok(started) => started,
        Err(StartError::Keys(_)) if !schema_ready => {
            tokio::select! {
                () = wait_for_schema(&db) => {}
                () = shutdown_signal() => return Ok(()),
            }
            schema_ready = true;
            start(db.clone(), &settings, Arc::new(SystemClock))
                .await
                .map_err(|error| (FAILED, error.to_string()))?
        }
        Err(error) => return Err((FAILED, error.to_string())),
    };
    if state.spool().pending() > 0 {
        tracing::info!(
            "The spool has {} events from the last run. The worker writes them first.",
            state.spool().pending()
        );
    }

    let listener = TcpListener::bind(addr).await.map_err(|error| {
        (
            FAILED,
            format!("rustybar-ingest cannot listen on {addr}: {error}."),
        )
    })?;

    tracing::info!(
        "rustybar-ingest listens on {addr}. The database is {}. The spool is {}.",
        db.driver(),
        settings.spool_dir.display()
    );

    let (stop, stopped) = watch::channel(false);
    let worker_task = tokio::spawn(run_worker(
        state.clone(),
        worker,
        schema_ready,
        stopped.clone(),
    ));
    let background_task = tokio::spawn(state.clone().run_background(stopped));

    let served = axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;

    // The worker finishes its batch. The events that it did not write stay
    // in the spool for the next start.
    let _ = stop.send(true);
    let _ = worker_task.await;
    let _ = background_task.await;
    served.map_err(|error| (FAILED, format!("The HTTP server stopped: {error}.")))?;

    db.close().await;
    tracing::info!("rustybar-ingest stopped.");

    Ok(())
}

/// Runs the worker. While the schema is not ready, the worker waits and the
/// events stay in the spool.
async fn run_worker(
    state: AppState,
    worker: Worker,
    schema_ready: bool,
    mut stop: watch::Receiver<bool>,
) {
    if !schema_ready {
        state.metrics().set_worker(|w| w.waiting_for_schema = true);
        tokio::select! {
            () = wait_for_schema(state.db()) => {}
            _ = stop.changed() => return,
        }
        state.metrics().set_worker(|w| w.waiting_for_schema = false);
        tracing::info!(
            "The schema is ready. The worker writes the events of the spool to the database."
        );
    }
    worker.run(stop).await;
}

async fn wait_for_schema(db: &Db) {
    schema::wait(
        db,
        EXPECTED_MIGRATION,
        SCHEMA_POLL,
        SCHEMA_REPORT_EVERY,
        |reason| {
            tracing::warn!(
                "rustybar-ingest is waiting for the schema. {reason} The ingest checks again every {} seconds.",
                SCHEMA_POLL.as_secs()
            );
        },
    )
    .await;
}

/// Waits for SIGTERM (from s6 or Docker) or for Ctrl+C.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
