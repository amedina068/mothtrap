//! The worker: it reads the spool, normalizes and scrubs each event,
//! computes the grouping, and writes the events to the database in batches.
//! One batch is one transaction.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use ingest_core::model::{Endpoint, Event, Level, Protocol};
use ingest_core::normalize::{self, NormalizeError, Received};
use ingest_core::{grouping, payload, time, trim};
use ingest_db::NewEvent;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::AppState;
use crate::keys::Snapshot;
use crate::spool::{Reader, Record};

/// The version of the spool record format.
const RECORD_VERSION: u8 = 1;
/// The time that the worker waits for new records before it checks again.
const IDLE_WAIT: Duration = Duration::from_secs(1);
/// The first wait after a database error. It doubles up to `MAX_BACKOFF`.
const FIRST_BACKOFF: Duration = Duration::from_millis(200);
const MAX_BACKOFF: Duration = Duration::from_secs(10);

/// The facts that the HTTP handler writes in front of each spooled event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub v: u8,
    pub protocol: Protocol,
    pub endpoint: Endpoint,
    pub project_id: i64,
    pub key_id: i64,
    /// A lowercase UUID with hyphens.
    pub event_id: String,
    /// The model time format.
    pub received_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ip: Option<String>,
}

/// The source of a spooled event.
pub struct Source {
    pub protocol: Protocol,
    pub endpoint: Endpoint,
    pub project_id: i64,
    pub key_id: i64,
}

impl Meta {
    pub fn new(
        source: &Source,
        event_id: String,
        received_at: &DateTime<Utc>,
        client_ip: Option<String>,
    ) -> Self {
        Self {
            v: RECORD_VERSION,
            protocol: source.protocol,
            endpoint: source.endpoint,
            project_id: source.project_id,
            key_id: source.key_id,
            event_id,
            received_at: time::to_model(received_at),
            client_ip,
        }
    }

    /// The spool record: the meta JSON, a newline, and the event.
    pub fn record(&self, event: &[u8]) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(self).expect("the meta serializes");
        bytes.push(b'\n');
        bytes.extend_from_slice(event);
        bytes
    }
}

/// Splits a spool record into the meta and the event bytes.
pub fn split_record(bytes: &[u8]) -> Option<(Meta, &[u8])> {
    let newline = bytes.iter().position(|b| *b == b'\n')?;
    let meta: Meta = serde_json::from_slice(&bytes[..newline]).ok()?;
    Some((meta, &bytes[newline + 1..]))
}

/// Why the worker dropped a record.
#[derive(Debug, PartialEq, Eq)]
pub enum DropReason {
    /// The record cannot be read.
    Damaged,
    /// The project was deleted after the handler accepted the event.
    NoProject,
    /// The event is not valid JSON or not an object.
    Invalid(String),
    /// The event stays larger than 1 MiB after the trim steps.
    TooLarge,
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Fatal => "fatal",
        Level::Error => "error",
        Level::Warning => "warning",
        Level::Info => "info",
        Level::Debug => "debug",
    }
}

/// Normalizes, scrubs and groups one record. This is the CPU work of the
/// worker. It does no I/O.
pub fn prepare(bytes: &[u8], snapshot: &Snapshot) -> Result<NewEvent, DropReason> {
    let (meta, raw) = split_record(bytes).ok_or(DropReason::Damaged)?;
    let project = snapshot
        .project(meta.project_id)
        .ok_or(DropReason::NoProject)?;
    let json: serde_json::Value =
        serde_json::from_slice(raw).map_err(|error| DropReason::Invalid(error.to_string()))?;
    let received_at = time::parse_text(&meta.received_at).ok_or(DropReason::Damaged)?;
    let received = Received {
        event_id: meta.event_id.clone(),
        received_at,
        client_ip: meta.client_ip.clone(),
        endpoint: meta.endpoint,
    };
    let event = match meta.protocol {
        Protocol::Sentry => normalize::sentry::normalize(&json, &received),
        Protocol::Rollbar => normalize::rollbar::normalize(&json, &received),
    }
    .map_err(|error: NormalizeError| DropReason::Invalid(error.to_string()))?;

    let mut event = project.scrubber.scrub(event);
    if !trim::fit(&mut event) {
        return Err(DropReason::TooLarge);
    }
    Ok(new_event(
        &event,
        meta.project_id,
        project.grouping_version,
        &received_at,
    ))
}

fn new_event(
    event: &Event,
    project_id: i64,
    grouping_version: i64,
    received_at: &DateTime<Utc>,
) -> NewEvent {
    let grouping = grouping::group(event);
    let encoded = payload::encode(event).expect("a model event serializes");
    NewEvent {
        project_id,
        event_id: event.event_id.clone(),
        received_at: time::to_db(received_at),
        received_hour: time::hour_to_db(received_at),
        occurred_at: time::parse_text(&event.timestamp).map(|t| time::to_db(&t)),
        environment: event.environment.clone(),
        release: event.release.clone(),
        level: level_name(event.level).into(),
        platform: Some(event.platform.clone()),
        user_id: event.user.as_ref().and_then(|user| user.id.clone()),
        payload: encoded.bytes,
        payload_size: encoded.json_size as i64,
        tags: event
            .tags
            .iter()
            .flatten()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        fingerprint: grouping.fingerprint,
        secondary_hash: grouping.secondary_hash,
        grouping_version,
        title: grouping.title,
        culprit: grouping.culprit,
    }
}

pub struct Worker {
    state: AppState,
    reader: Reader,
    batch_size: usize,
}

impl Worker {
    pub fn new(state: AppState, reader: Reader, batch_size: usize) -> Self {
        Self {
            state,
            reader,
            batch_size: batch_size.max(1),
        }
    }

    /// Runs until `stop` changes to true. It finishes the current batch
    /// first.
    pub async fn run(mut self, mut stop: watch::Receiver<bool>) {
        let mut backoff = FIRST_BACKOFF;
        loop {
            if *stop.borrow() {
                return;
            }
            match self.step().await {
                Ok(0) => {
                    tokio::select! {
                        () = self.reader.wait(IDLE_WAIT) => {}
                        _ = stop.changed() => {}
                    }
                }
                Ok(_) => backoff = FIRST_BACKOFF,
                Err(error) => {
                    tracing::warn!(%error, "The worker cannot write to the database. It tries again in {} ms.", backoff.as_millis());
                    self.state
                        .metrics()
                        .set_worker(|w| w.last_error = Some(error.to_string()));
                    tokio::select! {
                        () = tokio::time::sleep(backoff) => {}
                        _ = stop.changed() => {}
                    }
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }
    }

    /// Processes the records until the spool has no committed record. The
    /// tests use it. Returns the number of records.
    pub async fn run_until_idle(&mut self) -> Result<usize, sqlx::Error> {
        let mut total = 0;
        loop {
            let count = self.step().await?;
            if count == 0 {
                return Ok(total);
            }
            total += count;
        }
    }

    /// Reads one batch and writes it. Returns the number of records. When
    /// the database fails, the records stay in the spool, and the next call
    /// reads them again.
    async fn step(&mut self) -> Result<usize, sqlx::Error> {
        let records = self.reader.read(self.batch_size).map_err(sqlx::Error::Io)?;
        if records.is_empty() {
            return Ok(0);
        }
        if let Some((meta, _)) = split_record(&records[0].bytes) {
            let oldest = time::parse_text(&meta.received_at);
            self.state
                .metrics()
                .set_worker(|w| w.oldest_pending = oldest);
        }
        let count = records.len();
        let end = records[count - 1].end;
        match self.write(records).await {
            Ok(()) => {
                self.reader
                    .ack(end, count as u64)
                    .map_err(sqlx::Error::Io)?;
                let now = self.state.now();
                self.state.metrics().set_worker(|w| {
                    w.batches += 1;
                    w.last_batch_at = Some(now);
                    w.last_error = None;
                    w.oldest_pending = None;
                });
                Ok(count)
            }
            Err(error) => {
                self.reader.rewind();
                Err(error)
            }
        }
    }

    async fn write(&self, records: Vec<Record>) -> Result<(), sqlx::Error> {
        let snapshot = self.state.keys().snapshot();
        let prepared = {
            let snapshot = Arc::clone(&snapshot);
            tokio::task::spawn_blocking(move || {
                records
                    .iter()
                    .map(|record| prepare(&record.bytes, &snapshot))
                    .collect::<Vec<_>>()
            })
            .await
            .map_err(|error| sqlx::Error::Protocol(format!("the worker task failed: {error}")))?
        };

        let now = self.state.now();
        let metrics = self.state.metrics();
        let mut events = Vec::with_capacity(prepared.len());
        for result in prepared {
            match result {
                Ok(event) => events.push(event),
                Err(reason) => {
                    tracing::warn!(?reason, "The worker dropped an event.");
                    metrics.dropped.add(1, &now);
                }
            }
        }
        if events.is_empty() {
            return Ok(());
        }

        let db = self.state.db();
        let rules = &snapshot.rules;
        let result = match db
            .write_batch(&events, rules, &now)
            .await
            .map_err(ingest_db::WriteError::into_inner)
        {
            Ok(result) => result,
            Err(error) => {
                // When the database answers, one event of the batch is bad.
                // Write the events one by one and drop the bad event.
                if events.len() == 1 || db.ping().await.is_err() {
                    return Err(error);
                }
                tracing::warn!(%error, "A batch failed. The worker writes its events one by one.");
                let mut total = ingest_db::BatchResult::default();
                for event in &events {
                    match db
                        .write_batch(std::slice::from_ref(event), rules, &now)
                        .await
                        .map_err(ingest_db::WriteError::into_inner)
                    {
                        Ok(one) => {
                            total.inserted += one.inserted;
                            total.duplicates += one.duplicates;
                        }
                        Err(error) => {
                            if db.ping().await.is_err() {
                                return Err(error);
                            }
                            tracing::error!(%error, event_id = %event.event_id, "The database refused an event. The worker dropped it.");
                            metrics.dropped.add(1, &now);
                        }
                    }
                }
                total
            }
        };
        metrics.processed.add(result.inserted as u64, &now);
        metrics.dropped.add(result.duplicates as u64, &now);
        metrics.duplicates.add(result.duplicates as u64, &now);
        Ok(())
    }
}
