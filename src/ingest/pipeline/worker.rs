//! The worker: it reads the spool, normalizes and scrubs each event,
//! computes the grouping, and writes the events to the database in batches.
//! One batch is one transaction.

use std::collections::BTreeMap;
use std::io;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::ingest::store::schema::{self, EXPECTED_MIGRATION, SchemaError};
use crate::ingest::store::{
    self, BatchResult, ClientNames, NewDeploy, NewEvent, SearchValues, StoredCounts, ThresholdRule, WaitLimits,
    WriteError,
};
use chrono::{DateTime, Utc};
use ingest_core::client;
use ingest_core::finish::{self, FinishError};
use ingest_core::grouping::{Grouping, Old};
use ingest_core::model::{Endpoint, Event, Level, Protocol};
use ingest_core::normalize::mothtrap::Batch;
use ingest_core::normalize::{self, NormalizeError, Received};
use ingest_core::search::{self, UserValues};
use ingest_core::symbolicate::{self, Maps, NoMaps};
use ingest_core::{deploy, time};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::task::JoinError;

use crate::ingest::AppState;
use crate::ingest::dead_letter::{self, DeadLetter};
use crate::ingest::keys::Snapshot;
use crate::ingest::losses::Reason;
use crate::ingest::metrics::Dropped;
use crate::ingest::pipeline::recent_ids::RecentIds;
use crate::ingest::pipeline::spool::{Attempt, Position, Reader, Record};
use crate::ingest::source_maps::{Need, SourceMaps};
use crate::services::platforms;
use crate::support::event_payload;

/// The version of the spool record format that the handlers write.
///
/// - 1: the records of the Sentry and Rollbar routes of v0.8.0 and older.
/// - 2: adds the optional fields `sdk` and `sent_at` for the event items of a v1 batch, and the
///   values `rustybar` and `batch` of `protocol` and `endpoint`.
/// - 3: adds the field `item` with the value `deploy` for a deploy item of protocol 1.2.
///
/// The worker reads each version from `OLDEST_RECORD_VERSION` to `RECORD_VERSION`, so a spool
/// that an older binary wrote drains after an upgrade. An older binary cannot read a v1 batch
/// record. The worker drops a record of a newer version as damaged. v0.9.0 removed the Sentry and
/// Rollbar routes, so the worker drops a record of these protocols as invalid.
pub const RECORD_VERSION: u8 = 3;
/// The version of an event record. An event needs no field of version 3, so an older binary still
/// reads the events of the spool. Only a deploy record has version 3.
const EVENT_RECORD_VERSION: u8 = 2;
/// The drop reason of a spool record of the Sentry or Rollbar routes of v0.8.0 and older.
const REMOVED_PROTOCOL: &str = "the Sentry and Rollbar protocols were removed in v0.9.0";
/// The oldest version of the spool record format that the worker reads.
pub const OLDEST_RECORD_VERSION: u8 = 1;
/// The worker logs the schema wait one time in this time.
const SCHEMA_REPORT_EVERY: Duration = Duration::from_secs(30);
/// The first wait after a database error. It doubles up to `MAX_BACKOFF`.
const FIRST_BACKOFF: Duration = Duration::from_millis(200);
const MAX_BACKOFF: Duration = Duration::from_secs(10);
/// The time that the worker waits for a ping before it drops an event that
/// the database refused. A ping that does not answer in time is an outage.
const PING_TIMEOUT: Duration = Duration::from_secs(2);
/// The attempts of one record with an unknown database error. Then the
/// worker moves the record to the dead-letter folder.
const MAX_UNKNOWN_ATTEMPTS: u32 = 5;
/// The tries of one record that stops the process, or that panics. Then the worker moves the
/// record to the dead-letter folder.
const MAX_CRASHES: u32 = 2;
/// The time limit of one database write. A connection that hangs must not stop the worker: after
/// the limit, the write is `Unavailable`, and the worker tries again after the backoff. A batch
/// that reaches the limit is also too large for this database now, so the next batch is smaller
/// (`Worker::too_slow`). A wait for a lock ends at one half of the limit, so a locked database
/// does not reach the limit.
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
/// The time limits that one event can reach alone. Then the worker moves it to the dead-letter
/// folder. Each try has two times the time of the try before it: 60, 120, 240 and 480 seconds.
const MAX_SLOW_WRITES: u32 = 4;
/// The bytes of the records that the worker parses at the same time (`prepare_groups`).
const PREPARE_BYTES: usize = 1024 * 1024;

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
    /// The `User-Agent` header of the HTTP call of a browser key. An older binary does not know the
    /// field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Version 2: the `sdk` object of the v1 batch of the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk: Option<serde_json::Value>,
    /// Version 2: the `sent_at` time of the v1 batch of the event, as the SDK sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<String>,
    /// Version 3: the item type of a v1 batch item. An event record has no `item` field.
    #[serde(default, skip_serializing_if = "RecordItem::is_event")]
    pub item: RecordItem,
    /// The id hashes of the other events that this record counts (`http::issue_limit`). An older
    /// binary does not know the field and counts one event.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "id_hashes")]
    pub others: Vec<u64>,
    /// True for an event of a browser key. The alert rules use it (`alerts::dispatcher`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
}

/// The hash of an event id. A UUID has 122 random bits or a time and 74 random bits, so 64 mixed
/// bits are sufficient to find the retries of two minutes.
pub fn id_hash(id: &str) -> u64 {
    uuid::Uuid::parse_str(id).map_or(0, |id| {
        let (high, low) = id.as_u64_pair();
        high ^ low
    })
}

/// A list of id hashes as one base64 text: 11 characters for each hash.
mod id_hashes {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD_NO_PAD;
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub fn serialize<S: Serializer>(hashes: &[u64], serializer: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = hashes.iter().flat_map(|hash| hash.to_le_bytes()).collect();
        serializer.serialize_str(&STANDARD_NO_PAD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u64>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = STANDARD_NO_PAD.decode(text).map_err(de::Error::custom)?;
        let (hashes, rest) = bytes.as_chunks();
        if rest.is_empty() {
            Ok(hashes.iter().map(|bytes| u64::from_le_bytes(*bytes)).collect())
        } else {
            Err(de::Error::custom("the id hashes have a wrong length"))
        }
    }
}

/// The item type of a spool record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordItem {
    /// An event of each protocol.
    #[default]
    Event,
    /// A deploy of protocol 1.2. `event_id` of the meta is the client id of the deploy.
    Deploy,
}

impl RecordItem {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes the field by reference")]
    fn is_event(&self) -> bool {
        *self == RecordItem::Event
    }
}

/// The source of a spooled event.
pub struct Source {
    pub protocol: Protocol,
    pub endpoint: Endpoint,
    pub project_id: i64,
    pub key_id: i64,
    /// True for a browser key.
    pub browser: bool,
}

impl Meta {
    pub fn new(source: &Source, event_id: String, received_at: &DateTime<Utc>, client_ip: Option<String>) -> Self {
        Self {
            v: EVENT_RECORD_VERSION,
            protocol: source.protocol,
            endpoint: source.endpoint,
            project_id: source.project_id,
            key_id: source.key_id,
            event_id,
            received_at: time::to_model(received_at),
            client_ip,
            user_agent: None,
            sdk: None,
            sent_at: None,
            item: RecordItem::Event,
            others: Vec::new(),
            browser: source.browser,
        }
    }

    /// The events that the record counts.
    pub fn events(&self) -> usize {
        1 + self.others.len()
    }

    /// The meta of a deploy item of a v1 batch: version 3 with `item = deploy`.
    #[must_use]
    pub fn deploy(mut self) -> Self {
        self.v = RECORD_VERSION;
        self.item = RecordItem::Deploy;
        self
    }

    /// The meta of an event item of a v1 batch: it also keeps the fields of the batch that the
    /// normalizer copies into each event.
    #[must_use]
    pub fn with_batch(mut self, batch: Batch) -> Self {
        self.sdk = batch.sdk;
        self.sent_at = batch.sent_at;
        self
    }

    /// The spool record: the meta JSON, a newline, and the event.
    pub fn record(&self, event: &[u8]) -> serde_json::Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec(self)?;
        bytes.push(b'\n');
        bytes.extend_from_slice(event);
        Ok(bytes)
    }
}

/// Splits a spool record into the meta and the event bytes. A record of an unknown version gives
/// `None`.
pub fn split_record(bytes: &[u8]) -> Option<(Meta, &[u8])> {
    let newline = bytes.iter().position(|b| *b == b'\n')?;
    let meta: Meta = serde_json::from_slice(&bytes[..newline]).ok()?;
    if !(OLDEST_RECORD_VERSION..=RECORD_VERSION).contains(&meta.v) {
        return None;
    }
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
        Level::Critical => "critical",
        Level::Error => "error",
        Level::Warning => "warning",
        Level::Info => "info",
        Level::Debug => "debug",
    }
}

/// One record after the CPU work of the worker.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "nearly each record is an event, so a box of the event costs one allocation for each event"
)]
pub enum Prepared {
    Event(NewEvent),
    Deploy(NewDeploy),
}

/// One record after the parse step.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "nearly each record is an event, so a box of the event costs one allocation for each event"
)]
pub enum Parsed {
    Event(Normalized),
    Deploy(NewDeploy),
}

/// A normalized event before the source maps, the scrubber and the grouping.
#[derive(Debug)]
pub struct Normalized {
    pub project_id: i64,
    pub key_id: i64,
    pub browser: bool,
    pub received_at: DateTime<Utc>,
    pub event: Event,
    /// The id hashes of the other events that the record counts.
    pub others: Vec<u64>,
}

/// The groups of the records that the worker prepares together, in the order of the records. The
/// records of a group have at most `PREPARE_BYTES` together. A larger record is a group of its own.
fn prepare_groups(records: &[Record]) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    let (mut start, mut bytes) = (0, 0);
    for (index, record) in records.iter().enumerate() {
        if index > start && bytes + record.bytes.len() > PREPARE_BYTES {
            groups.push(start..index);
            (start, bytes) = (index, 0);
        }
        bytes += record.bytes.len();
    }
    if start < records.len() {
        groups.push(start..records.len());
    }
    groups
}

/// Normalizes, scrubs and groups one event record with no source map, or reads one deploy record.
/// This is the CPU work of the worker. It does no I/O.
pub fn prepare(bytes: &[u8], snapshot: &Snapshot) -> Result<Prepared, DropReason> {
    match parse(bytes, snapshot)? {
        Parsed::Event(normalized) => finish(normalized, snapshot, &mut NoMaps, false).map(Prepared::Event),
        Parsed::Deploy(deploy) => Ok(Prepared::Deploy(deploy)),
    }
}

/// Normalizes one event record, or reads one deploy record.
pub fn parse(bytes: &[u8], snapshot: &Snapshot) -> Result<Parsed, DropReason> {
    let (mut meta, raw) = split_record(bytes).ok_or(DropReason::Damaged)?;
    snapshot.project(meta.project_id).ok_or(DropReason::NoProject)?;
    let json: serde_json::Value =
        serde_json::from_slice(raw).map_err(|error| DropReason::Invalid(error.to_string()))?;
    let received_at = time::parse_text(&meta.received_at).ok_or(DropReason::Damaged)?;
    if meta.item == RecordItem::Deploy {
        return new_deploy(&meta, &json, &received_at).map(Parsed::Deploy);
    }
    let received = Received {
        event_id: event_id(&meta, raw),
        received_at,
        client_ip: meta.client_ip.clone(),
        user_agent: meta.user_agent.clone(),
        endpoint: meta.endpoint,
    };
    if matches!(meta.protocol, Protocol::Sentry | Protocol::Rollbar) {
        return Err(DropReason::Invalid(REMOVED_PROTOCOL.into()));
    }
    let batch = Batch {
        sdk: meta.sdk.take(),
        sent_at: meta.sent_at.take(),
    };
    let event = normalize::mothtrap::normalize(&json, &batch, &received)
        .map_err(|error: NormalizeError| DropReason::Invalid(error.to_string()))?;

    Ok(Parsed::Event(Normalized {
        project_id: meta.project_id,
        key_id: meta.key_id,
        browser: meta.browser,
        received_at,
        event,
        others: meta.others,
    }))
}

/// The id of an event. It is the id that the SDK sent, except for a crawler.
///
/// A crawler renders each page with a fixed clock and the same random numbers, so its SDK makes the same
/// ids on each page. Thus the id of its event comes from the id and the data. Two errors get two ids. A
/// retry sends the same data, so it gets the same id.
fn event_id(meta: &Meta, data: &[u8]) -> String {
    if !meta.user_agent.as_deref().is_some_and(client::is_robot) {
        return meta.event_id.clone();
    }
    let digest = Sha256::new()
        .chain_update(meta.event_id.as_bytes())
        .chain_update(data)
        .finalize();
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);

    uuid::Builder::from_random_bytes(bytes).into_uuid().to_string()
}

/// Applies the source maps to one normalized event, then scrubs and groups it
/// (`ingest_core::finish`). `old_issues` is true when the project can have an issue with a hash of the
/// old rules.
pub fn finish(
    normalized: Normalized,
    snapshot: &Snapshot,
    maps: &mut impl Maps,
    old_issues: bool,
) -> Result<NewEvent, DropReason> {
    let Normalized {
        project_id,
        key_id,
        browser,
        received_at,
        mut event,
        others,
    } = normalized;
    let project = snapshot.project(project_id).ok_or(DropReason::NoProject)?;
    symbolicate::symbolicate(&mut event, maps);

    let (event, grouping) = finish::finish(event, &project.scrubber).map_err(|error| match error {
        FinishError::Scrub(error) => DropReason::Invalid(error.to_string()),
        FinishError::TooLarge => DropReason::TooLarge,
    })?;
    let mut new = new_event(&event, grouping, project_id, &received_at)?;
    new.search = search_values(&event);
    Ok(NewEvent {
        key_id,
        browser,
        others,
        issue_limit: project.issue_limit_per_minute,
        old: old_issues.then(|| Old::new(event)),
        ..new
    })
}

/// The row of a deploy record. The HTTP handler checked the deploy, so a deploy that breaks a rule
/// here is a damaged record.
fn new_deploy(meta: &Meta, json: &serde_json::Value, received_at: &DateTime<Utc>) -> Result<NewDeploy, DropReason> {
    let deploy = deploy::parse(json).map_err(|error| DropReason::Invalid(error.to_string()))?;

    Ok(NewDeploy::new(
        meta.project_id,
        meta.event_id.clone(),
        deploy,
        received_at,
    ))
}

fn new_event(
    event: &Event,
    grouping: Grouping,
    project_id: i64,
    received_at: &DateTime<Utc>,
) -> Result<NewEvent, DropReason> {
    // The shared codec of `events.payload`, the same one that the pages read with.
    let value = serde_json::to_value(event).map_err(|error| DropReason::Invalid(error.to_string()))?;
    let json_size = event_payload::json(&value).len();
    let payload = event_payload::encode(&value);
    Ok(NewEvent {
        project_id,
        event_id: event.event_id.clone(),
        received_at: time::to_db(received_at),
        received_hour: time::hour_to_db(received_at),
        occurred_at: time::parse_text(&event.timestamp).map(|t| time::to_db(&t)),
        environment: event.environment.clone(),
        release: event.release.clone(),
        level: level_name(event.level).into(),
        platform: Some(event.platform.clone()),
        project_platform: platforms::of_event(event.sdk.as_ref().map(|sdk| sdk.name.as_str()), &event.platform),
        user_id: event.user.as_ref().and_then(|user| user.id.clone()),
        client: client_names(event),
        search: SearchValues::default(),
        payload,
        payload_size: i64::try_from(json_size).unwrap_or(i64::MAX),
        tags: event
            .tags
            .iter()
            .flatten()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        fingerprint: grouping.fingerprint,
        secondary_hash: grouping.secondary_hash,
        version_2: grouping.version_2,
        old: None,
        title: grouping.title,
        culprit: grouping.culprit,
        key_id: 0,
        browser: false,
        others: Vec::new(),
        known: false,
        known_others: 0,
        issue_limit: None,
    })
}

/// The users and the path that the issue search finds, as the event has them after the PII rules.
fn search_values(event: &Event) -> SearchValues {
    let users = event.user.as_ref().map_or_else(UserValues::default, |user| {
        UserValues::new(user.id.as_deref(), user.username.as_deref(), user.email.as_deref())
    });
    let path = event
        .request
        .as_ref()
        .and_then(|request| request.url.as_deref())
        .and_then(search::path);

    SearchValues { users, path }
}

/// The names come from the header after the PII rules, as `event.client` of the issue page.
fn client_names(event: &Event) -> ClientNames {
    let headers = event.request.as_ref().and_then(|request| request.headers.as_ref());
    let is_tag = |key: &str| event.tags.as_ref().is_some_and(|tags| tags.contains_key(key));
    client::user_agent(headers).map_or_else(ClientNames::default, |text| {
        ClientNames::new(client::parse(text), is_tag)
    })
}

impl DropReason {
    /// The loss that the project shows. A project that is gone shows nothing.
    fn loss(&self) -> Option<Reason> {
        match self {
            DropReason::Damaged | DropReason::Invalid(_) => Some(Reason::Invalid),
            DropReason::NoProject => None,
            DropReason::TooLarge => Some(Reason::TooLarge),
        }
    }

    fn metric(&self) -> Dropped {
        match self {
            DropReason::Damaged => Dropped::Damaged,
            DropReason::Invalid(_) => Dropped::Invalid,
            DropReason::NoProject => Dropped::NoProject,
            DropReason::TooLarge => Dropped::TooLarge,
        }
    }
}

/// An error that stops a batch. The records that the worker did not finish
/// stay in the spool, and the worker tries again after a wait.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    /// The database did not write an event. The class of the error tells
    /// the worker to keep, drop, or retry the event.
    #[error(transparent)]
    Db(#[from] WriteError),
    /// The worker cannot read or acknowledge the records of the spool.
    #[error("the worker cannot read or update the spool")]
    Spool(#[from] io::Error),
    /// A blocking task of the worker panicked or was cancelled.
    #[error("a blocking task of the worker failed")]
    Join(#[from] JoinError),
    /// The key cache never loaded from the database. With no projects, the worker would drop
    /// each event as an event of a deleted project, so it reads no record.
    #[error("the worker waits for the first load of the keys and the projects")]
    KeysNotLoaded,
}

/// Writes a batch with a time limit. None when the write does not end before `limit`: the time
/// limit drops the write, and the database rolls its transaction back. A commit that started before
/// the limit can still end. The next try then finds the events in the database and counts them as
/// duplicates. A wait for a lock ends at `lock_limit`, with an `Unavailable` error.
async fn write_in_time(
    limit: Duration,
    lock_limit: Duration,
    events: &[NewEvent],
    rules: &[ThresholdRule],
    stored: &StoredCounts,
    now: &DateTime<Utc>,
) -> Option<Result<BatchResult, WriteError>> {
    // The server ends a statement after the worker dropped it: one quarter later, so the worker
    // always sees its own time limit first.
    let waits = WaitLimits {
        lock: lock_limit,
        statement: limit + limit / 4,
    };
    let write = store::write_batch(events, rules, stored, waits, now);
    tokio::time::timeout(limit, write).await.ok()
}

/// The result of `write`, or `Unavailable` when it does not end before `limit`. The time limit
/// drops the write, and the database rolls its transaction back.
async fn within<T>(limit: Duration, write: impl Future<Output = Result<T, WriteError>>) -> Result<T, WriteError> {
    tokio::time::timeout(limit, write)
        .await
        .unwrap_or_else(|_| Err(over_time(limit)))
}

/// The error of a write that reaches its time limit.
fn over_time(limit: Duration) -> WriteError {
    WriteError::Unavailable(laravel::Error::msg(format!(
        "the database write did not end in {} seconds",
        limit.as_secs()
    )))
}

/// The time limit of a write of one event that did not end in time `times` times before.
fn more_time(limit: Duration, times: u32) -> Duration {
    limit * (1 << times.min(MAX_SLOW_WRITES - 1))
}

/// The batch limit after a batch that the worker finished: one quarter more, and at most `most`.
fn next_limit(limit: usize, most: usize) -> usize {
    limit.saturating_add(limit.div_ceil(4)).min(most)
}

/// The message of an error and of each error in its source chain, joined with ": ".
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Returns true when `ping` succeeds before `limit`. A ping that fails or
/// does not end in time is false.
async fn answers_in_time<E>(ping: impl Future<Output = Result<(), E>>, limit: Duration) -> bool {
    matches!(tokio::time::timeout(limit, ping).await, Ok(Ok(())))
}

/// What one call of `Worker::write` did.
struct Progress {
    /// The records at the start of the batch that the worker finished:
    /// written, or dropped.
    done: usize,
    /// The error that stopped the batch. The records after `done` stay in
    /// the spool.
    error: Option<WorkerError>,
}

impl Progress {
    /// The worker finished all `count` records of the batch.
    fn finished(count: usize) -> Self {
        Self {
            done: count,
            error: None,
        }
    }

    /// The worker finished the records before `index`, then `error`
    /// stopped it.
    fn stopped(index: usize, error: impl Into<WorkerError>) -> Self {
        Self {
            done: index,
            error: Some(error.into()),
        }
    }
}

/// A write that reached its time limit: the limit, the events of the write, and the records of
/// its batch.
#[derive(Clone, Copy)]
struct SlowWrite {
    limit: Duration,
    events: usize,
    records: usize,
}

pub struct Worker {
    state: AppState,
    /// The reader reads and deletes files, so it runs on the blocking threads (`on_reader`). The
    /// mutex keeps the reader in the worker when a step is cancelled during a blocking call.
    reader: Arc<Mutex<Reader>>,
    batch_size: usize,
    /// The time limit of one database write (`WRITE_TIMEOUT`).
    write_time_limit: Duration,
    /// The most records of the next batch, at most `batch_size`. A write that reaches the time
    /// limit makes it smaller, and each batch that the worker finishes makes it larger again.
    batch_limit: usize,
    /// The record that reached the time limit alone (the end of the record) and the number of
    /// times.
    slow: Option<(Position, u32)>,
    dead_letter: DeadLetter,
    /// The record with an `Unknown` error (the end of the record) and its
    /// failed attempts.
    unknown: Option<(Position, u32)>,
    /// True from a read until the step acknowledged or rewound its records. A step that panics
    /// or that is cancelled leaves it true, and the next step rewinds the reader first.
    /// Otherwise the next ack would also acknowledge the records that no step wrote.
    unfinished: bool,
    /// The records of a work that did not end: the process stopped, or the work panicked. The
    /// worker reads these records one by one, so it finds the record that is the cause.
    crashed: Option<Attempt>,
    /// The uploaded source maps and their cache.
    maps: Arc<SourceMaps>,
    /// The stored events of each issue and key in the last two minutes, for the limit of the issue.
    stored: StoredCounts,
    /// The ids of the last two minutes, for the retries of the SDKs.
    recent: RecentIds,
    /// If each project has issues with a hash of the old rules. The worker asks the database one time
    /// for each project. A new issue never has such a hash, so `false` stays correct.
    old_issues: BTreeMap<i64, bool>,
}

impl Worker {
    pub fn new(state: AppState, reader: Reader, batch_size: usize, maps: SourceMaps) -> Self {
        let dead_letter = DeadLetter::new(state.spool().dir(), dead_letter::DEFAULT_MAX_BYTES);
        Self {
            crashed: Attempt::read(state.spool().dir()),
            maps: Arc::new(maps),
            state,
            reader: Arc::new(Mutex::new(reader)),
            batch_size: batch_size.max(1),
            write_time_limit: WRITE_TIMEOUT,
            batch_limit: batch_size.max(1),
            slow: None,
            dead_letter,
            unknown: None,
            unfinished: false,
            stored: StoredCounts::default(),
            recent: RecentIds::default(),
            old_issues: BTreeMap::new(),
        }
    }

    pub fn set_write_time_limit(&mut self, limit: Duration) {
        self.write_time_limit = limit;
    }

    /// Processes the records until the spool has no committed record. The
    /// tests use it. Returns the number of records.
    pub async fn run_until_idle(&mut self) -> Result<usize, WorkerError> {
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
    /// the database fails, the worker acknowledges the records that it
    /// finished. The other records stay in the spool, and the next call
    /// reads them again.
    async fn step(&mut self) -> Result<usize, WorkerError> {
        if !self.state.keys().snapshot().is_loaded() {
            return Err(WorkerError::KeysNotLoaded);
        }
        if self.unfinished {
            self.on_reader(Reader::rewind).await?;
            self.unfinished = false;
        }
        // The flag goes on before the read: a step that is cancelled while it waits for the
        // read leaves the read to end on its blocking thread, and the reader moves on.
        self.unfinished = true;
        let batch_size = if self.crashed.is_some() { 1 } else { self.batch_limit };
        let records = self.on_reader(move |reader| reader.read(batch_size)).await??;
        if records.is_empty() {
            self.unfinished = false;
            return Ok(0);
        }
        let result = self.write_and_ack(records).await;
        self.unfinished = false;
        result
    }

    /// Writes the records of one read and acknowledges the records that the worker finished.
    async fn write_and_ack(&mut self, records: Vec<Record>) -> Result<usize, WorkerError> {
        if let Some((meta, _)) = split_record(&records[0].bytes) {
            let oldest = time::parse_text(&meta.received_at);
            self.state.metrics().set_worker(|w| w.oldest_pending = oldest);
        }
        let count = records.len();
        let ends: Vec<Position> = records.iter().map(|record| record.end).collect();
        let progress = self.write(records).await;
        match progress.error {
            None => {
                let end = ends[count - 1];
                self.on_reader(move |reader| reader.ack(end, count as u64)).await??;
                self.batch_limit = next_limit(self.batch_limit, self.batch_size);
                let now = self.state.now();
                self.state.metrics().set_worker(|w| {
                    w.batches += 1;
                    w.last_batch_at = Some(now);
                    w.last_error = None;
                    w.oldest_pending = None;
                });
                Ok(count)
            }
            Some(error) if progress.done == 0 => {
                self.on_reader(Reader::rewind).await?;
                Err(error)
            }
            Some(error) => {
                let end = ends[progress.done - 1];
                let done = progress.done as u64;
                let acked = self
                    .on_reader(move |reader| {
                        let acked = reader.ack(end, done);
                        reader.rewind_to(end);
                        acked
                    })
                    .await?;
                acked?;
                Err(error)
            }
        }
    }

    /// Runs `work` on the reader on a blocking thread. A read can copy 8 MiB from the disk, and
    /// an ack deletes files and writes the cursor.
    async fn on_reader<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Reader) -> T + Send + 'static,
    ) -> Result<T, JoinError> {
        let reader = Arc::clone(&self.reader);
        tokio::task::spawn_blocking(move || work(&mut reader.lock().unwrap_or_else(PoisonError::into_inner))).await
    }

    async fn write(&mut self, records: Vec<Record>) -> Progress {
        let (first, last) = (records[0].end, records[records.len() - 1].end);
        let tries = self.crashed.map_or(0, |crashed| crashed.tries_of(last));
        if tries >= MAX_CRASHES {
            self.give_up(&records[0]).await;
            return Progress::finished(records.len());
        }
        let attempt = Attempt {
            first,
            last,
            tries: tries + 1,
        };
        let bound = self.crashed.replace(attempt).map(|crashed| crashed.last);
        let snapshot = self.state.keys().snapshot();
        // A parsed event can be 40 times larger than its record, so the worker prepares the records
        // in groups (`prepare_groups`), and only the prepared events of a group stay.
        let records = Arc::new(records);
        let mut prepared = Vec::with_capacity(records.len());
        let mut maps = self.maps.batch();
        // The projects of the batch, each with true when it has issues with a hash of the old rules.
        let mut old_issues = BTreeMap::new();
        for group in prepare_groups(&records) {
            let parsed = {
                let (records, snapshot) = (Arc::clone(&records), Arc::clone(&snapshot));
                let dir = self.state.spool().dir().to_owned();
                tokio::task::spawn_blocking(move || {
                    attempt.during(&dir, || {
                        records[group]
                            .iter()
                            .map(|record| parse(&record.bytes, &snapshot))
                            .collect::<Vec<_>>()
                    })
                })
                .await
            };
            let parsed = match parsed {
                Ok(parsed) => parsed,
                Err(error) => return Progress::stopped(0, error),
            };

            // --- No mark is on the disk from here to the next CPU step. Put each call to the
            // database here: a stop of the server during a wait must not count against an event.
            //
            // The rows of the source maps come from the database before the CPU step, so the CPU
            // step reads only the files of the maps.
            let needs: Vec<Need> = parsed
                .iter()
                .filter_map(|result| match result {
                    Ok(Parsed::Event(normalized)) => Need::of(normalized.project_id, &normalized.event),
                    _ => None,
                })
                .collect();
            if !needs.is_empty() {
                self.maps.prefetch(&needs).await;
            }
            self.find_old_issues(&parsed, &mut old_issues).await;
            // --- The mark is on the disk again in this CPU step.
            let finished = {
                let (snapshot, old_issues) = (Arc::clone(&snapshot), old_issues.clone());
                let dir = self.state.spool().dir().to_owned();
                tokio::task::spawn_blocking(move || {
                    attempt.during(&dir, || {
                        let finished = parsed
                            .into_iter()
                            .map(|result| match result? {
                                Parsed::Event(normalized) => {
                                    let release = normalized.event.release.clone();
                                    let old = old_issues.get(&normalized.project_id) == Some(&true);
                                    let mut resolver = maps.resolver(normalized.project_id, release.as_deref());
                                    finish(normalized, &snapshot, &mut resolver, old).map(Prepared::Event)
                                }
                                Parsed::Deploy(deploy) => Ok(Prepared::Deploy(deploy)),
                            })
                            .collect::<Vec<_>>();
                        (finished, maps)
                    })
                })
                .await
            };
            match finished {
                Ok((finished, batch)) => {
                    prepared.extend(finished);
                    maps = batch;
                }
                Err(error) => return Progress::stopped(0, error),
            }
        }
        let used = maps.into_used();
        // The work ended. The records of the old mark after these ones still go one by one.
        self.crashed = bound.filter(|bound| *bound > last).map(|bound| Attempt {
            first,
            last: bound,
            tries: 0,
        });
        if !used.is_empty() {
            self.maps.touch(used, &self.state.now()).await;
        }

        // The record index of each event and each deploy, and the drops of the prepare step.
        let mut indexes = Vec::with_capacity(prepared.len());
        let mut events = Vec::with_capacity(prepared.len());
        let mut deploys = Vec::new();
        let mut drops = Vec::new();
        for (index, result) in prepared.into_iter().enumerate() {
            match result {
                Ok(Prepared::Event(event)) => {
                    indexes.push(index);
                    events.push(event);
                }
                Ok(Prepared::Deploy(deploy)) => deploys.push((index, deploy)),
                Err(reason) => drops.push((index, reason)),
            }
        }

        let now = self.state.now();
        // The deploys first, each in a short transaction of its own. A deploy that must stay in
        // the spool stops the batch at its record, so the events after it wait too.
        let stopped = self.write_deploys(&records, &deploys, &now).await;
        let limit = stopped.as_ref().map_or(records.len(), |progress| progress.done);
        let keep = indexes.iter().take_while(|index| **index < limit).count();
        let written = self
            .write_events(&records[..limit], &indexes[..keep], &mut events[..keep], &now)
            .await;
        let done = match (written.error, stopped) {
            (None, Some(stopped)) => stopped,
            (error, _) => Progress {
                done: written.done,
                error,
            },
        };
        // Count only the drops of the finished records. The other records
        // come back in the next read.
        let metrics = self.state.metrics();
        for (index, reason) in drops.iter().filter(|(index, _)| *index < done.done) {
            let meta = split_record(&records[*index].bytes).map(|(meta, _)| meta);
            tracing::warn!(
                ?reason,
                project_id = meta.as_ref().map(|meta| meta.project_id),
                event_id = meta.as_ref().map(|meta| meta.event_id.as_str()),
                key_id = meta.as_ref().map(|meta| meta.key_id),
                "The worker dropped an event."
            );
            metrics.drop_events(reason.metric(), 1, &now);
            if let (Some(meta), Some(loss)) = (&meta, reason.loss())
                && meta.item == RecordItem::Event
            {
                self.state.losses().add(meta.project_id, loss, meta.events(), now);
            }
        }
        done
    }

    /// Adds the projects of the events to `asked`, each with true when the project has issues with a
    /// hash of the old rules. The batch asks one time for each project. When the database does not
    /// answer, a project counts as one of them, and the next batch asks again.
    async fn find_old_issues(&mut self, parsed: &[Result<Parsed, DropReason>], asked: &mut BTreeMap<i64, bool>) {
        for result in parsed {
            let Ok(Parsed::Event(Normalized { project_id, .. })) = result else {
                continue;
            };
            if asked.contains_key(project_id) {
                continue;
            }
            let old = match self.old_issues.get(project_id) {
                Some(old) => *old,
                None => match within(self.write_time_limit, store::has_old_issues(*project_id)).await {
                    Ok(old) => {
                        self.old_issues.insert(*project_id, old);
                        old
                    }
                    Err(_) => true,
                },
            };
            asked.insert(*project_id, old);
        }
    }

    /// Moves a record that stopped the process `MAX_CRASHES` times to the dead-letter folder and
    /// counts it as lost. If the move fails, the worker still drops the record. Else the record
    /// stops the process again after each restart.
    async fn give_up(&mut self, record: &Record) {
        let now = self.state.now();
        let meta = split_record(&record.bytes).map(|(meta, _)| meta);
        let (project_id, event_id) = meta
            .as_ref()
            .map_or((0, String::new()), |meta| (meta.project_id, meta.event_id.clone()));
        let (dead_letter, id, bytes) = (self.dead_letter.clone(), event_id.clone(), record.bytes.clone());
        let written = tokio::task::spawn_blocking(move || {
            let written = dead_letter.write(&now, &id, &bytes);
            let spool = dead_letter.dir().parent().unwrap_or_else(|| dead_letter.dir());
            if let Err(error) = Attempt::clear(spool) {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "The worker cannot delete its mark in the spool folder."
                );
            }
            written
        })
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)));
        match written {
            Ok(path) => tracing::error!(
                project_id,
                event_id,
                tries = MAX_CRASHES,
                file = %path.display(),
                "The process stopped each time that the worker read this event. The worker moved the event to the dead-letter folder. Report it as a bug of Mothtrap."
            ),
            Err(error) => tracing::error!(
                project_id,
                event_id,
                tries = MAX_CRASHES,
                error = &error as &dyn std::error::Error,
                "The process stopped each time that the worker read this event. The worker cannot write the event to the dead-letter folder, so it dropped the event. Report it as a bug of Mothtrap."
            ),
        }
        self.crashed = None;
        self.state.metrics().drop_events(Dropped::Crashed, 1, &now);
        if let Some(meta) = meta.filter(|meta| meta.item == RecordItem::Event) {
            self.state
                .losses()
                .add(meta.project_id, Reason::NotStored, meta.events(), now);
        }
    }

    /// Writes the events of a batch. `indexes[i]` is the record of
    /// `events[i]`. When the batch fails, the worker writes the events one
    /// by one, so it can find and drop the event that the database refuses.
    async fn write_events(
        &mut self,
        records: &[Record],
        indexes: &[usize],
        events: &mut [NewEvent],
        now: &DateTime<Utc>,
    ) -> Progress {
        let all = Progress::finished(records.len());
        if events.is_empty() {
            return all;
        }
        let snapshot = self.state.keys().snapshot();
        let rules = &snapshot.rules;
        self.recent.mark(events);
        let lock_limit = self.write_time_limit / 2;
        // Only an event that is alone in the write gets more time after a time limit.
        let limit = match indexes {
            [index] => self.time_for(records[*index].end),
            _ => self.write_time_limit,
        };
        let batch_error = match write_in_time(limit, lock_limit, events, rules, &self.stored, now).await {
            Some(Ok(result)) => {
                self.count_written(events, result, now);
                return all;
            }
            Some(Err(error @ WriteError::Unavailable(_))) => {
                return Progress::stopped(indexes[0], error);
            }
            Some(Err(error)) => error,
            None => {
                let index = indexes[0];
                let target = Target::of_event(&events[0]);
                let slow = SlowWrite {
                    limit,
                    events: events.len(),
                    records: records.len(),
                };
                return match self.too_slow(slow, &records[index], &target, now).await {
                    None => all,
                    Some(error) => Progress::stopped(index, error),
                };
            }
        };

        // The error of a batch of one event is the error of that event.
        if let ([event], [index]) = (&*events, indexes) {
            let target = Target::of_event(event);
            return match self
                .handle_write_error(batch_error, &records[*index], &target, now)
                .await
            {
                None => all,
                Some(error) => Progress::stopped(*index, error),
            };
        }

        // Write the batch again, one event in each transaction.
        tracing::warn!(error = %batch_error, "A batch failed. The worker writes its events one by one.");
        for (event, &index) in events.chunks_mut(1).zip(indexes) {
            // The events before this one can have its id, or the database refused them.
            self.recent.mark(event);
            let limit = self.time_for(records[index].end);
            let error = match write_in_time(limit, lock_limit, event, rules, &self.stored, now).await {
                Some(Ok(result)) => {
                    self.count_written(event, result, now);
                    continue;
                }
                Some(Err(error)) => {
                    let target = Target::of_event(&event[0]);
                    self.handle_write_error(error, &records[index], &target, now).await
                }
                None => {
                    let target = Target::of_event(&event[0]);
                    // The next batch starts at this event and has no other record.
                    self.batch_limit = 1;
                    let slow = SlowWrite {
                        limit,
                        events: 1,
                        records: 1,
                    };
                    self.too_slow(slow, &records[index], &target, now).await
                }
            };
            if let Some(error) = error {
                return Progress::stopped(index, error);
            }
        }
        all
    }

    /// The time limit of a write of the event of this record alone.
    fn time_for(&self, record: Position) -> Duration {
        match self.slow {
            Some((end, times)) if end == record => more_time(self.write_time_limit, times),
            _ => self.write_time_limit,
        }
    }

    /// Decides what to do after a write that reached its time limit. Returns the error when the
    /// event of `record`, the first event of the write, must stay in the spool. Returns None when
    /// the worker moved that event to the dead-letter folder.
    ///
    /// A batch of more events becomes smaller, down to one record. An event that is alone gets two
    /// times more time for each next try, and goes to the dead-letter folder after
    /// `MAX_SLOW_WRITES` tries. A database that does not answer a ping is not slow but down, so
    /// that try does not count.
    async fn too_slow(
        &mut self,
        write: SlowWrite,
        record: &Record,
        event: &Target<'_>,
        now: &DateTime<Utc>,
    ) -> Option<WriteError> {
        let error = over_time(write.limit);
        if !self.database_answers().await {
            return Some(error);
        }
        let log = log_context(&error, event);
        if write.events > 1 {
            self.batch_limit = (write.records / 2).max(1);
            log.in_scope(|| {
                tracing::warn!(
                    events = write.events,
                    next_records = self.batch_limit,
                    "A batch did not end in time. The worker tries a smaller batch."
                );
            });
            return Some(error);
        }
        self.batch_limit = (write.records / 2).max(1);
        let times = match self.slow {
            Some((end, times)) if end == record.end => times + 1,
            _ => 1,
        };
        self.slow = Some((record.end, times));
        if times < MAX_SLOW_WRITES {
            log.in_scope(|| {
                tracing::warn!(
                    times,
                    "The write of an event did not end in time. The worker tries it again with more time."
                );
            });
            return Some(error);
        }
        match self.move_to_dead_letter(record, event, now).await {
            Ok(()) => {
                self.slow = None;
                log.in_scope(|| {
                    tracing::warn!(
                        times,
                        "The write of an event did not end in time many times. The worker moved the event to the dead-letter folder."
                    );
                });
                None
            }
            Err(io_error) => {
                log.in_scope(|| {
                    tracing::error!(
                        error = %io_error,
                        "The worker cannot write to the dead-letter folder. The event stays in the spool."
                    );
                });
                Some(error)
            }
        }
    }

    /// Writes the record to the dead-letter folder, and counts its event as dropped and lost.
    async fn move_to_dead_letter(
        &mut self,
        record: &Record,
        event: &Target<'_>,
        now: &DateTime<Utc>,
    ) -> io::Result<()> {
        let dead_letter = self.dead_letter.clone();
        let (at, event_id, bytes) = (*now, event.id.to_owned(), record.bytes.clone());
        tokio::task::spawn_blocking(move || dead_letter.write(&at, &event_id, &bytes))
            .await
            .unwrap_or_else(|error| Err(io::Error::other(error)))?;
        self.state.metrics().drop_events(Dropped::DbUnknown, 1, now);
        self.lose(record, event, now);
        Ok(())
    }

    /// Writes each deploy of a batch. `deploys[i].0` is the record of the deploy. Returns the
    /// progress of the first deploy that must stay in the spool, or `None` when the worker wrote
    /// or dropped each deploy.
    async fn write_deploys(
        &mut self,
        records: &[Record],
        deploys: &[(usize, NewDeploy)],
        now: &DateTime<Utc>,
    ) -> Option<Progress> {
        for (index, deploy) in deploys {
            match within(self.write_time_limit, store::write_deploy(deploy, now)).await {
                Ok(true) => warn_on_other_repository(deploy).await,
                Ok(false) => {
                    self.state.metrics().drop_events(Dropped::Duplicate, 1, now);
                }
                Err(error) => {
                    let target = Target::of_deploy(deploy);
                    if let Some(error) = self.handle_write_error(error, &records[*index], &target, now).await {
                        return Some(Progress::stopped(*index, error));
                    }
                }
            }
        }
        None
    }

    /// Counts the result of a transaction that committed.
    fn count_written(&mut self, events: &[NewEvent], result: BatchResult, now: &DateTime<Utc>) {
        self.recent.remember(events);
        self.stored.add(result.stored);
        let metrics = self.state.metrics();
        let processed = result.inserted + result.sampled + result.discarded;
        metrics.processed.add(processed as u64, now);
        metrics.drop_events(Dropped::Duplicate, result.duplicates as u64, now);
    }

    /// Decides what to do with the error of one event. Returns None when
    /// the worker dropped the event, or moved it to the dead-letter folder.
    /// Returns the error when the event must stay in the spool.
    ///
    /// The worker drops an event only when the database also answers a
    /// ping in time. During an outage, it never drops an event.
    async fn handle_write_error(
        &mut self,
        error: WriteError,
        record: &Record,
        event: &Target<'_>,
        now: &DateTime<Utc>,
    ) -> Option<WriteError> {
        match &error {
            WriteError::Unavailable(_) => Some(error),
            WriteError::Refused { reason, .. } => {
                let reason = *reason;
                if !self.database_answers().await {
                    return Some(error);
                }
                log_context(&error, event).in_scope(|| {
                    tracing::warn!(?reason, "The database refused an event. The worker dropped it.");
                });
                self.state.metrics().drop_events(Dropped::DbRefused, 1, now);
                self.lose(record, event, now);
                None
            }
            WriteError::Unknown { .. } => {
                if !self.database_answers().await {
                    return Some(error);
                }
                self.retry_or_dead_letter(error, record, event, now).await
            }
        }
    }

    /// An event with an unknown error stays in the spool for
    /// `MAX_UNKNOWN_ATTEMPTS` attempts. Then the worker moves it to the
    /// dead-letter folder. If the move fails, the event stays in the spool.
    async fn retry_or_dead_letter(
        &mut self,
        error: WriteError,
        record: &Record,
        event: &Target<'_>,
        now: &DateTime<Utc>,
    ) -> Option<WriteError> {
        let log = log_context(&error, event);
        let attempts = match self.unknown {
            Some((end, attempts)) if end == record.end => attempts + 1,
            _ => 1,
        };
        if attempts < MAX_UNKNOWN_ATTEMPTS {
            self.unknown = Some((record.end, attempts));
            log.in_scope(|| {
                tracing::warn!(
                    attempts,
                    "The database returned an unknown error for an event. The worker tries the event again."
                );
            });
            return Some(error);
        }
        match self.move_to_dead_letter(record, event, now).await {
            Ok(()) => {
                self.unknown = None;
                log.in_scope(|| {
                    tracing::warn!(
                        attempts,
                        "The database returned an unknown error for an event many times. The worker moved the event to the dead-letter folder."
                    );
                });
                None
            }
            Err(io_error) => {
                log.in_scope(|| {
                    tracing::error!(
                        error = %io_error,
                        "The worker cannot write to the dead-letter folder. The event stays in the spool."
                    );
                });
                Some(error)
            }
        }
    }

    /// Counts an event that the database did not store as lost. A deploy is not an event.
    fn lose(&self, record: &Record, event: &Target<'_>, now: &DateTime<Utc>) {
        if let Some((meta, _)) = split_record(&record.bytes)
            && meta.item == RecordItem::Event
        {
            self.state
                .losses()
                .add(event.project_id, Reason::NotStored, meta.events(), *now);
        }
    }

    async fn database_answers(&self) -> bool {
        answers_in_time(store::ping(), PING_TIMEOUT).await
    }
}

/// The state of the worker between two runs of the `ingest-worker` tick: the wait after a
/// database error, and the checks before the first write.
pub struct Runner {
    worker: Worker,
    backoff: Duration,
    /// The time of the next try after an error.
    retry_at: Option<Instant>,
    schema_ready: bool,
    /// The time between two schema checks while the worker waits for the schema.
    schema_poll: Duration,
    schema_checked_at: Option<Instant>,
    schema_reported_at: Option<Instant>,
}

impl Runner {
    pub fn new(worker: Worker, schema_poll: Duration) -> Self {
        Self {
            worker,
            backoff: FIRST_BACKOFF,
            retry_at: None,
            schema_ready: false,
            schema_poll,
            schema_checked_at: None,
            schema_reported_at: None,
        }
    }

    pub fn worker(&mut self) -> &mut Worker {
        &mut self.worker
    }

    /// Writes the records until the spool is empty. After an error, the next run waits the
    /// backoff: 200 ms, doubling up to 10 s. While one of the checks of `check_ready` fails, it
    /// checks again every 2 seconds and writes nothing.
    pub async fn run(&mut self) {
        let now = Instant::now();
        if self.retry_at.is_some_and(|at| now < at) || !self.schema_ready(now).await {
            return;
        }
        loop {
            match self.worker.step().await {
                Ok(0) => {
                    self.retry_at = None;
                    return;
                }
                Ok(_) => self.backoff = FIRST_BACKOFF,
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        backoff_ms = u64::try_from(self.backoff.as_millis()).unwrap_or(u64::MAX),
                        "The worker stopped a batch. It tries again after the backoff."
                    );
                    self.worker
                        .state
                        .metrics()
                        .set_worker(|w| w.last_error = Some(chain(&error)));
                    self.retry_at = Some(Instant::now() + self.backoff);
                    self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
                    return;
                }
            }
        }
    }

    async fn schema_ready(&mut self, now: Instant) -> bool {
        if self.schema_ready {
            return true;
        }
        if self
            .schema_checked_at
            .is_some_and(|at| now.duration_since(at) < self.schema_poll)
        {
            return false;
        }
        self.schema_checked_at = Some(now);
        let metrics = self.worker.state.metrics();
        match self.check_ready().await {
            Ok(()) => {
                if self.schema_reported_at.is_some() {
                    tracing::info!("The database is ready. The worker writes the events of the spool to it.");
                }
                metrics.set_worker(|w| w.waiting_for_schema = false);
                self.schema_ready = true;
                true
            }
            Err(error) => {
                metrics.set_worker(|w| w.waiting_for_schema = true);
                if self
                    .schema_reported_at
                    .is_none_or(|at| now.duration_since(at) >= SCHEMA_REPORT_EVERY)
                {
                    log_schema_wait(&error, self.schema_poll);
                    self.schema_reported_at = Some(now);
                }
                false
            }
        }
    }

    /// The schema has the expected migration, the key cache has loaded from the database, and the
    /// check for events of an old version is done.
    /// When the start could not load the keys, for example because the database came up late,
    /// this check loads them. Before that load, the worker cannot tell a deleted project from an
    /// unknown one, and it would drop the spooled events.
    /// The check for old events comes before each write: a batch moves the mark of the newest
    /// event, and after that no start can find the events below the mark.
    async fn check_ready(&self) -> Result<(), NotReady> {
        schema::check(EXPECTED_MIGRATION).await?;
        let keys = self.worker.state.keys();
        if !keys.snapshot().is_loaded() {
            keys.reload().await.map_err(NotReady::Keys)?;
        }
        store::reopen_backfill().await.map_err(NotReady::OldEvents)?;
        Ok(())
    }
}

/// Why the worker does not write yet.
#[derive(Debug, thiserror::Error)]
enum NotReady {
    #[error(transparent)]
    Schema(#[from] SchemaError),
    /// `laravel::Error` is not a `std::error::Error`, so the message carries it.
    #[error("the ingest cannot load the keys and the projects: {0}")]
    Keys(laravel::Error),
    #[error("the ingest cannot look for events of an old version: {0}")]
    OldEvents(laravel::Error),
}

fn log_schema_wait(reason: &NotReady, poll: Duration) {
    tracing::warn!(
        reason = reason as &dyn std::error::Error,
        poll_seconds = poll.as_secs(),
        "The ingest worker is waiting for the schema, the keys and the check for old events. It writes no event until they are ready."
    );
}

/// The record that the database did not write: the project and the event id, or the client id of a
/// deploy.
struct Target<'a> {
    project_id: i64,
    id: &'a str,
}

impl<'a> Target<'a> {
    fn of_event(event: &'a NewEvent) -> Self {
        Self {
            project_id: event.project_id,
            id: &event.event_id,
        }
    }

    fn of_deploy(deploy: &'a NewDeploy) -> Self {
        Self {
            project_id: deploy.project_id,
            id: &deploy.client_id,
        }
    }
}

/// Logs a warning when a new deploy names another repository than the repository link of its
/// project. The link stays the source of the code links, so the worker keeps the deploy. A
/// failed read of the link logs nothing: the check is only an aid for the operator. The REST deploy
/// route calls it too.
pub async fn warn_on_other_repository(deploy: &NewDeploy) {
    let Some(repository) = deploy.commit_repository.as_deref() else {
        return;
    };
    let link = crate::services::code_links::link_for(crate::models::ProjectId::new(deploy.project_id)).await;
    if let Ok(Some(link)) = link {
        let linked = format!("{}/{}", link.owner, link.name);
        if !linked.eq_ignore_ascii_case(repository) {
            tracing::warn!(
                project_id = deploy.project_id,
                deploy = %deploy.client_id,
                repository,
                linked = %linked,
                "A deploy names another repository than the repository link of the project. Mothtrap keeps the deploy."
            );
        }
    }
}

/// The log fields of an event or a deploy that the database did not write: the
/// project, the event id, the class and the code of the error. The span
/// has the ERROR level, so it is on for each log line of the worker. It
/// never has the event data or the message of the database.
fn log_context(error: &WriteError, event: &Target<'_>) -> tracing::Span {
    tracing::error_span!(
        "write_error",
        project_id = event.project_id,
        event_id = %event.id,
        class = error.class(),
        code = error.code().unwrap_or("none"),
    )
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    #[tokio::test]
    async fn a_ping_that_does_not_end_in_time_is_not_an_answer() {
        let limit = Duration::from_millis(50);
        assert!(answers_in_time(async { Ok::<(), ()>(()) }, limit).await);
        assert!(!answers_in_time(async { Err::<(), ()>(()) }, limit).await);
        let hung = std::future::pending::<Result<(), ()>>();
        assert!(!answers_in_time(hung, limit).await);
    }

    #[tokio::test]
    async fn a_write_that_does_not_end_in_time_is_unavailable() {
        let hung = std::future::pending::<Result<(), WriteError>>();
        let result = within(Duration::from_millis(50), hung).await;
        assert_matches!(result, Err(WriteError::Unavailable(_)));
        assert!(within(Duration::from_millis(50), async { Ok(()) }).await.is_ok());
    }

    #[test]
    fn each_next_try_of_a_slow_event_has_two_times_more_time() {
        let times: Vec<u64> = (0..6).map(|times| more_time(WRITE_TIMEOUT, times).as_secs()).collect();

        assert_eq!(times, [60, 120, 240, 480, 480, 480]);
    }

    #[test]
    fn the_batch_limit_grows_back_in_steps() {
        let steps: Vec<usize> =
            std::iter::successors(Some(1), |&limit| (limit < 500).then(|| next_limit(limit, 500))).collect();

        assert_eq!(steps[..8], [1, 2, 3, 4, 5, 7, 9, 12]);
        assert_eq!(steps.last(), Some(&500));
        assert!(steps.len() < 30, "{steps:?}");
    }

    #[test]
    fn the_prepare_groups_keep_the_order_and_the_size_limit() {
        let record = |size: usize| Record {
            end: Position { segment: 0, offset: 0 },
            bytes: vec![0; size],
        };
        let records = |sizes: &[usize]| sizes.iter().map(|size| record(*size)).collect::<Vec<_>>();
        // The start and the end of each group.
        let groups = |sizes: &[usize]| {
            let groups = prepare_groups(&records(sizes));
            groups
                .into_iter()
                .map(|group| (group.start, group.end))
                .collect::<Vec<_>>()
        };
        let half = PREPARE_BYTES / 2;

        assert_eq!(groups(&[]), []);
        assert_eq!(groups(&[1, 1, 1]), [(0, 3)]);
        assert_eq!(groups(&[half, half, 1]), [(0, 2), (2, 3)]);
        // A record that is larger than the limit is a group of its own.
        assert_eq!(groups(&[PREPARE_BYTES * 3]), [(0, 1)]);
        assert_eq!(groups(&[1, PREPARE_BYTES + 1, 1, 1]), [(0, 1), (1, 2), (2, 4)]);
    }

    #[test]
    fn a_spool_error_is_not_a_database_error() {
        let error = WorkerError::from(io::Error::other("disk gone"));
        assert_matches!(error, WorkerError::Spool(_));
        assert!(error.to_string().contains("spool"), "{error}");
    }

    #[test]
    fn an_error_prints_its_cause_one_time() {
        let error = WorkerError::from(io::Error::other("disk gone"));
        assert_eq!(error.to_string(), "the worker cannot read or update the spool");
        assert_eq!(chain(&error), "the worker cannot read or update the spool: disk gone");
    }

    #[tokio::test]
    async fn a_failed_prepare_task_is_a_join_error() {
        let task = tokio::spawn(std::future::pending::<()>());
        task.abort();
        let error = WorkerError::from(task.await.unwrap_err());
        assert_matches!(error, WorkerError::Join(_));
    }
}
