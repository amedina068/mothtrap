//! `GET /healthz`: the health of the database, the spool and the worker.

use std::net::IpAddr;

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::ingest::{AppState, VERSION, store};

/// Returns 200 when the database answers and 503 when it does not. NGINX serves it as
/// `/ingest/healthz`. `docs/ingest-health.md` describes the JSON.
///
/// Only a client on the loopback gets the full JSON. Every other client, also a request through
/// NGINX from another host, gets only `status`.
pub async fn report(state: &AppState, client: IpAddr) -> (StatusCode, Value) {
    let local = client.is_unspecified() || client.is_loopback();
    let up = match store::ping().await {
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
        return (code, json!({ "status": status }));
    }
    let ingest = state.metrics().report(&state.now(), state.spool());
    (
        code,
        json!({
            "status": status,
            "version": VERSION,
            "database": { "driver": store::driver_name(), "status": status },
            "ingest": ingest,
        }),
    )
}
