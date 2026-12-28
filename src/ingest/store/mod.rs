//! The reads and writes of the ingest, on the database layer of the app. `docs/schema.md` gives
//! each column and its writer.
//!
//! Each query is written one time with `?` placeholders. `sql` converts the placeholders for the
//! dialect of the connection: SQLite keeps `?`, and Postgres gets `$n` with the casts of `?ts`,
//! `?uuid` and `?json`.
//!
//! A batch of events is one short transaction. SQLite has one writer, so the transaction takes
//! the write lock with its first statement and does no other work than its SQL. The CPU work
//! (normalize, scrub, group, gzip) runs before, on a blocking thread.

mod discards;
pub mod error;
mod issue_clients;
mod issue_terms;
mod load;
mod losses;
mod mutes;
pub mod old_issues;
pub mod schema;
pub mod source_maps;
pub mod sql;
mod thresholds;

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use chrono::{DateTime, Utc};
use ingest_core::grouping::{Hashes, Old, Version};
use laravel::db::{self, Connection, Driver, Row, Transaction};

use self::mutes::{Ended, Mute, Windows};
pub use crate::ingest::store::error::{Backend, RefusedReason, WriteError};
pub use crate::ingest::store::issue_clients::ClientNames;
use crate::ingest::store::issue_clients::{IssueClients, KnownNames};
use crate::ingest::store::issue_terms::IssueTerms;
pub use crate::ingest::store::issue_terms::{
    BACKFILL_STEP, MAX_PATHS, PATH, SearchValues, TAG_PREFIX, USER, index_old_events, reopen_backfill,
};
pub use crate::ingest::store::load::{
    KeyRow, ProjectRow, Stamp, ThresholdRule, has_key, load_keys, load_projects, load_stamp, load_threshold_rules,
    ping, project_name, touch_key,
};
pub use crate::ingest::store::losses::write_losses;
pub use crate::ingest::store::old_issues::has_old_issues;
use crate::models::Level;
use crate::services::platforms::Platform;
use crate::support::transaction;

/// The format of a time column (`docs/schema.md`, "Value formats").
pub fn db_time(time: &DateTime<Utc>) -> String {
    time.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// One event that the worker writes. The times are in the database format.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    pub project_id: i64,
    /// A lowercase UUID with hyphens.
    pub event_id: String,
    pub received_at: String,
    /// The start of the hour of `received_at`.
    pub received_hour: String,
    pub occurred_at: Option<String>,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub level: String,
    pub platform: Option<String>,
    /// The platform for a project that has none (`services::platforms::of_event`).
    pub project_platform: Option<Platform>,
    pub user_id: Option<String>,
    pub client: ClientNames,
    /// The users and the path that the issue search finds.
    pub search: SearchValues,
    pub payload: Vec<u8>,
    pub payload_size: i64,
    pub tags: Vec<(String, String)>,
    pub fingerprint: String,
    pub secondary_hash: Option<String>,
    /// The hashes of version 2, for an event of an inline script (`Grouping::version_2`).
    pub version_2: Option<Hashes>,
    /// The facts for the hashes of version 1. `None` when the project has no issue with such a
    /// hash (`has_old_issues`).
    pub old: Option<Old>,
    pub title: String,
    pub culprit: Option<String>,
    pub key_id: i64,
    /// True for an event of a browser key, which each person can copy.
    pub browser: bool,
    /// The id hashes of the other events that this one counts: the repeats of a loop, which the
    /// ingest held as one record.
    pub others: Vec<u64>,
    /// True when the worker counted the event before (`pipeline::recent_ids`): the SDK sent it again.
    pub known: bool,
    /// The events of `others` that the worker counted before.
    pub known_others: usize,
    /// The events of one issue and one key in one minute that keep their details. `None` means no
    /// limit.
    pub issue_limit: Option<i64>,
}

impl NewEvent {
    /// The version of the hashes.
    const fn version(&self) -> Version {
        Version::of(self.version_2.as_ref())
    }

    /// The hashes of the event in the old rules, the newest rules first. Most events have none.
    fn old_hashes(&self) -> impl Iterator<Item = Hashes> {
        self.version_2.iter().cloned().chain(self.old.iter().map(Old::hashes))
    }

    /// True when an old issue or an old group that the second hash finds can take the hashes of the event.
    /// The second hash has the frames that are not of the app. So for an event of an inline script, it can
    /// find the error of a file, and a visitor can send such an event.
    fn takes_by_secondary_hash(&self) -> bool {
        self.version_2.is_none()
    }

    /// The start of the day of `received_at`, in the database format.
    fn received_day(&self) -> String {
        format!("{} 00:00:00", self.received_at.get(..10).unwrap_or(&self.received_at))
    }

    /// The start of the minute of `received_at`, in the database format.
    fn received_minute(&self) -> String {
        format!("{}:00", self.received_at.get(..16).unwrap_or(&self.received_at))
    }

    /// The start of the 10 seconds of `received_at`, in the database format.
    fn received_bucket(&self) -> String {
        format!("{}0", self.received_at.get(..18).unwrap_or(&self.received_at))
    }

    /// The events that count now. `in_database` is true when the event has a row.
    fn new_events(&self, in_database: bool) -> usize {
        self.others.len() - self.known_others + usize::from(!(self.known || in_database))
    }
}

/// The stored events of each issue and key in the last two minutes of the pair. The worker keeps
/// them in memory between two batches, so the limit of an issue needs no query. After a restart, an
/// issue can store its limit one more time in the minute.
///
/// Each key has its own count: a browser key is public, and its events must not use the examples of
/// a server key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredCounts {
    /// The counts by issue id and key id.
    issues: BTreeMap<(i64, i64), Minutes>,
    /// The names of the clients that `issue_clients` has.
    names: KnownNames,
}

/// True when the clock of the server went back: `minute` is more than `LATE_MINUTES` older than
/// `newest`. Then the memory of the two minutes must start again. If it does not, it waits until the
/// clock passes `newest`. The two texts start with a database time, down to the minute.
pub(crate) fn clock_went_back(minute: &str, newest: &str) -> bool {
    /// A record that waited for the spool is late by some seconds, not by minutes.
    const LATE_MINUTES: i64 = 3;
    let time = |text: &str| {
        let minute = text.get(..16).unwrap_or(text);
        chrono::NaiveDateTime::parse_from_str(minute, "%Y-%m-%d %H:%M").ok()
    };

    minute < newest
        && time(minute)
            .zip(time(newest))
            .is_some_and(|(minute, newest)| (newest - minute).num_minutes() > LATE_MINUTES)
}

/// The start of a minute and the stored events in it.
type MinuteCount = (String, i64);

/// The counts of the two newest minutes. The record of the repeats of a minute can come after the
/// first events of the next minute, so one minute is not sufficient.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Minutes {
    newest: MinuteCount,
    before: Option<MinuteCount>,
}

impl Minutes {
    fn get(&self, minute: &str) -> i64 {
        if self.newest.0 == minute {
            return self.newest.1;
        }
        match &self.before {
            Some((at, count)) if at == minute => *count,
            // Older than the two minutes: the count is gone, so the issue stores no more events.
            Some((at, _)) if minute < at.as_str() && !clock_went_back(minute, &self.newest.0) => i64::MAX,
            _ => 0,
        }
    }

    fn set(&mut self, minute: String, count: i64) {
        if self.newest.0 == minute {
            self.newest.1 = count;
        } else if clock_went_back(&minute, &self.newest.0) {
            self.newest = (minute, count);
            self.before = None;
        } else if minute > self.newest.0 {
            self.before = Some(std::mem::replace(&mut self.newest, (minute, count)));
        } else if self.before.as_ref().is_none_or(|(at, _)| *at <= minute) {
            self.before = Some((minute, count));
        }
    }
}

impl StoredCounts {
    /// The most pairs in memory. Over it, only the pairs of the newest minute stay.
    const MAX_ISSUES: usize = 10_000;

    fn get(&self, issue_id: i64, key_id: i64, minute: &str) -> i64 {
        self.issues
            .get(&(issue_id, key_id))
            .map_or(0, |minutes| minutes.get(minute))
    }

    fn set(&mut self, issue_id: i64, key_id: i64, minute: String, count: i64) {
        match self.issues.entry((issue_id, key_id)) {
            Entry::Occupied(mut minutes) => minutes.get_mut().set(minute, count),
            Entry::Vacant(place) => {
                place.insert(Minutes {
                    newest: (minute, count),
                    before: None,
                });
            }
        }
    }

    /// Takes the counts of a batch that committed.
    pub fn add(&mut self, batch: StoredCounts) {
        self.names.add(batch.names);
        for ((issue_id, key_id), minutes) in batch.issues {
            for (minute, count) in minutes.before.into_iter().chain([minutes.newest]) {
                self.set(issue_id, key_id, minute, count);
            }
        }
        if self.issues.len() > Self::MAX_ISSUES
            && let Some(newest) = self.issues.values().map(|minutes| &minutes.newest.0).max().cloned()
        {
            self.issues.retain(|_, minutes| minutes.newest.0 == newest);
        }
    }
}

/// One deploy that the worker writes (protocol 1.2). The times are in the database format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDeploy {
    pub project_id: i64,
    /// The client id of the item: a lowercase UUID with hyphens.
    pub client_id: String,
    pub release: String,
    pub environment: String,
    /// 7 to 40 lowercase hex characters.
    pub commit_sha: Option<String>,
    /// `owner/name`.
    pub commit_repository: Option<String>,
    pub name: Option<String>,
    pub url: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// `finished_at`, else `started_at`, else the time when the server received the batch.
    pub deployed_at: String,
}

impl NewDeploy {
    /// The row of a deploy that `ingest_core::deploy` checked. The ingest worker and the REST
    /// route both make the row here.
    pub fn new(
        project_id: i64,
        client_id: String,
        deploy: ingest_core::deploy::Deploy,
        received_at: &DateTime<Utc>,
    ) -> Self {
        let deployed_at = ingest_core::time::to_db(&deploy.deployed_at(*received_at));
        let (commit_sha, commit_repository) = match deploy.commit {
            Some(commit) => (Some(commit.sha), commit.repository),
            None => (None, None),
        };

        Self {
            project_id,
            client_id,
            deployed_at,
            started_at: deploy.started_at.as_ref().map(ingest_core::time::to_db),
            finished_at: deploy.finished_at.as_ref().map(ingest_core::time::to_db),
            release: deploy.release,
            environment: deploy.environment,
            commit_sha,
            commit_repository,
            name: deploy.name,
            url: deploy.url,
        }
    }
}

/// What one batch wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchResult {
    pub inserted: usize,
    /// The events that the batch counted with no details, because their issue is over its limit.
    pub sampled: usize,
    /// The events of a discarded group, which the batch only counted.
    pub discarded: usize,
    /// The new counts of the issues with a limit. The worker keeps them after the commit.
    pub stored: StoredCounts,
    /// The events that the worker or the database already had (the same project and event id). The
    /// worker drops them.
    pub duplicates: usize,
    pub new_issues: usize,
    pub regressions: usize,
    /// The muted issues that a count opened.
    pub ended_mutes: usize,
    pub threshold_signals: usize,
}

/// The state of an issue that the regression rule and the level rule read.
struct IssueState {
    id: i64,
    status: String,
    resolved_in_release: Option<String>,
    resolved_in_next_release: bool,
    level: String,
    /// The count that ends the mute of a muted issue.
    mute: Option<Mute>,
}

/// The `data` of a signal: `{"level": "fatal", "previous_level": "warning"}`. The dispatcher reads
/// the signal later, when the issue can have another level. `previous` is the level before the
/// event, when the event raised it. `ended` is the mute that the event ended: the signal then has
/// `{"mute": {"condition": "events", "count": 100}}`.
///
/// A signal of a browser key also has `BROWSER_KEY`. The dispatcher removes it from the messages.
fn level_data(event: &NewEvent, previous: Option<&str>, ended: Option<&Ended>) -> String {
    let mut data = serde_json::json!({ "level": event.level });
    if let Some(previous) = previous {
        data["previous_level"] = previous.into();
    }
    if let Some(ended) = ended {
        data["mute"] = ended.data();
    }
    mark_browser(&mut data, event);
    data.to_string()
}

/// The field of the signal data that says that the event came from a browser key.
pub const BROWSER_KEY: &str = "browser_key";

fn mark_browser(data: &mut serde_json::Value, event: &NewEvent) {
    if event.browser {
        data[BROWSER_KEY] = true.into();
    }
}

/// The severity of a level text. An unknown text is `None`, below each level.
fn severity(level: &str) -> Option<u8> {
    Level::parse(level).map(Level::severity)
}

/// An event that a batch counted on an issue. `stored` is false when the event has no row in
/// `events`.
#[derive(Clone, Copy)]
struct Counted<'a> {
    event: &'a NewEvent,
    stored: bool,
}

/// The events that a batch counted for each issue, by (project id, issue id), in the order of the
/// batch. The threshold rules read them.
type Touched<'a> = BTreeMap<(i64, i64), Vec<Counted<'a>>>;

/// The key of a row of `issue_sampled_counts`: the issue, the start of the 10 seconds, the level and
/// the environment.
type SampledKey<'a> = (i64, String, &'a str, &'a str);

/// The distinct (issue, value) pairs of a batch for `issue_environments` and `issue_releases`.
/// Each pair is one `INSERT ... ON CONFLICT DO NOTHING`, so a batch writes one statement for each
/// distinct pair, not one for each event. A row is `(issue_id, project_id, value)`. The values
/// come from `NewEvent`, so they have the cut of the `events` columns.
#[derive(Default)]
struct Pairs<'a> {
    environments: BTreeSet<(i64, i64, &'a str)>,
    releases: BTreeSet<(i64, i64, &'a str)>,
}

impl<'a> Pairs<'a> {
    /// Adds the pairs of one event. A null value adds no pair.
    fn add(&mut self, project_id: i64, issue_id: i64, event: &'a NewEvent) {
        if let Some(environment) = event.environment.as_deref() {
            self.environments.insert((issue_id, project_id, environment));
        }
        if let Some(release) = event.release.as_deref() {
            self.releases.insert((issue_id, project_id, release));
        }
    }
}

/// The decision of the regression rule for an event of a resolved issue (`docs/schema.md`,
/// `issues`). A release is first seen after another release when its `releases.id` is higher:
/// the ingest inserts the row of a release on its first event.
///
/// - `resolved_in_release` is null: a regression.
/// - The event has no release: not a regression.
/// - "Resolve in release X" (`next_release` false): an event of X, or of a release first seen
///   after X, is a regression. An event of an older release is not. While X has no row in
///   `releases`, no event came from X yet, so each release of an event is older.
/// - "Resolve in the next release" (`next_release` true): `resolved_in_release` is the latest
///   release at the resolve. An event of that release or of an older release is not a
///   regression. An event of a release first seen after it is. When that release has no row,
///   an event of another release is a regression.
fn is_regression(
    resolved_in_release: Option<&str>,
    next_release: bool,
    event_release: Option<&str>,
    release_ids: Option<(Option<i64>, Option<i64>)>,
) -> bool {
    let Some(resolved) = resolved_in_release else {
        return true;
    };
    let Some(release) = event_release else {
        return false;
    };
    if release == resolved {
        return !next_release;
    }
    match release_ids {
        Some((Some(event_id), Some(resolved_id))) => event_id > resolved_id,
        _ => next_release,
    }
}

/// One row of `issue_signals`.
struct Signal<'a> {
    project_id: i64,
    issue_id: i64,
    kind: &'static str,
    event_id: &'a str,
    alert_rule_id: Option<i64>,
    data: Option<String>,
}

impl<'a> Signal<'a> {
    fn new(project_id: i64, issue_id: i64, kind: &'static str, event_id: &'a str) -> Self {
        Self {
            project_id,
            issue_id,
            kind,
            event_id,
            alert_rule_id: None,
            data: None,
        }
    }
}

/// The default connection and its dialect.
fn connection() -> laravel::Result<(Connection, bool)> {
    let connection = db::default_connection()?;
    let pg = connection.driver() == Driver::Postgres;
    Ok((connection, pg))
}

/// The backend of the default connection, for the error classes.
pub fn backend() -> Backend {
    match db::default_connection().map(|connection| connection.driver()) {
        Ok(Driver::Postgres) => Backend::Postgres,
        _ => Backend::Sqlite,
    }
}

/// The Laravel name of the driver of the default connection: `sqlite` or `pgsql`.
pub fn driver_name() -> &'static str {
    match backend() {
        Backend::Postgres => "pgsql",
        Backend::Sqlite => "sqlite",
    }
}

/// Writes a batch of events in one transaction: the events and their tags, the issues and their
/// counters, the hourly counts, the new releases and environments, the issue filter pairs, and
/// the signals. `stored` has the stored events of each issue before the batch: an issue over its
/// limit only counts its events. The error has a class (`WriteError`), so the worker can drop an event that the
/// database refuses.
pub async fn write_batch(
    events: &[NewEvent],
    rules: &[ThresholdRule],
    stored: &StoredCounts,
    waits: WaitLimits,
    now: &DateTime<Utc>,
) -> Result<BatchResult, WriteError> {
    let result = async {
        let (connection, pg) = connection()?;
        connection
            .transaction(async |tx| {
                if pg {
                    limit_waits(tx, waits).await?;
                }
                write_in_transaction(tx, pg, events, rules, stored, now).await
            })
            .await
    }
    .await;
    result.map_err(|error| WriteError::classify(backend(), error))
}

/// The most time that the server of the database lets a batch write wait. SQLite has no such
/// limits: it has its busy timeout.
#[derive(Clone, Copy, Debug)]
pub struct WaitLimits {
    /// One wait for a lock. It ends with SQLSTATE 55P03, so a lock of another session is an error
    /// of the database, and the batch does not reach its time limit.
    pub lock: Duration,
    /// One statement. The worker drops a write that reaches its time limit, but Postgres continues
    /// the statement and keeps its locks. This limit ends it.
    pub statement: Duration,
}

/// Sets the limits for this transaction of Postgres.
async fn limit_waits(tx: &mut Transaction<'_>, waits: WaitLimits) -> laravel::Result<()> {
    let ms = |limit: Duration| format!("{}ms", limit.as_millis().max(1));
    q(
        tx,
        true,
        "SELECT set_config('lock_timeout', ?, TRUE), set_config('statement_timeout', ?, TRUE)",
    )
    .bind(ms(waits.lock))
    .bind(ms(waits.statement))
    .select_one()
    .await?;
    Ok(())
}

/// Writes one deploy in one transaction (`docs/ingest-v1.md`, section 12): the release and the
/// environment when they are new, the `deploys` row and, for a deploy with a commit, the commit of
/// the release. The release gets `released_at` from its first deploy. Returns false for a
/// duplicate client id: the transaction then changes nothing.
pub async fn write_deploy(deploy: &NewDeploy, now: &DateTime<Utc>) -> Result<bool, WriteError> {
    let result = async {
        let (connection, pg) = connection()?;
        connection
            .transaction(async |tx| write_deploy_in_transaction(tx, pg, deploy, now).await)
            .await
    }
    .await;
    result.map_err(|error| WriteError::classify(backend(), error))
}

async fn write_deploy_in_transaction(
    tx: &mut Transaction<'_>,
    pg: bool,
    deploy: &NewDeploy,
    now: &DateTime<Utc>,
) -> laravel::Result<bool> {
    transaction::take_write_lock(tx).await?;
    let now_text = db_time(now);

    q(
        tx,
        pg,
        "INSERT INTO releases (project_id, version, created_at, updated_at) \
         VALUES (?, ?, ?ts, ?ts) ON CONFLICT (project_id, version) DO NOTHING",
    )
    .bind(deploy.project_id)
    .bind(deploy.release.as_str())
    .bind(now_text.as_str())
    .bind(now_text.as_str())
    .statement()
    .await?;
    q(
        tx,
        pg,
        "INSERT INTO environments (project_id, name, is_hidden, created_at, updated_at) \
         VALUES (?, ?, ?, ?ts, ?ts) ON CONFLICT (project_id, name) DO NOTHING",
    )
    .bind(deploy.project_id)
    .bind(deploy.environment.as_str())
    .bind(false)
    .bind(now_text.as_str())
    .bind(now_text.as_str())
    .statement()
    .await?;
    let release_id: i64 = q(tx, pg, "SELECT id FROM releases WHERE project_id = ? AND version = ?")
        .bind(deploy.project_id)
        .bind(deploy.release.as_str())
        .select_one()
        .await?
        .ok_or_else(|| laravel::Error::msg("the release of the deploy has no row"))?
        .try_get(0)?;

    let inserted = q(
        tx,
        pg,
        "INSERT INTO deploys (project_id, release_id, client_id, environment, commit_sha, commit_repository, \
         name, url, started_at, finished_at, deployed_at, created_at) \
         VALUES (?, ?, ?uuid, ?, ?, ?, ?, ?, ?ts, ?ts, ?ts, ?ts) \
         ON CONFLICT (project_id, client_id) DO NOTHING RETURNING id",
    )
    .bind(deploy.project_id)
    .bind(release_id)
    .bind(deploy.client_id.as_str())
    .bind(deploy.environment.as_str())
    .bind(deploy.commit_sha.as_deref())
    .bind(deploy.commit_repository.as_deref())
    .bind(deploy.name.as_deref())
    .bind(deploy.url.as_deref())
    .bind(deploy.started_at.as_deref())
    .bind(deploy.finished_at.as_deref())
    .bind(deploy.deployed_at.as_str())
    .bind(now_text.as_str())
    .insert_returning()
    .await?
    .is_some();
    if !inserted {
        return Ok(false);
    }

    q(
        tx,
        pg,
        "UPDATE releases SET released_at = COALESCE(released_at, ?ts), updated_at = ?ts WHERE id = ?",
    )
    .bind(deploy.deployed_at.as_str())
    .bind(now_text.as_str())
    .bind(release_id)
    .statement()
    .await?;
    // The commit of a deploy wins over a SHA of the release name. The newer deploy wins.
    if let Some(sha) = deploy.commit_sha.as_deref() {
        q(
            tx,
            pg,
            "UPDATE releases SET commit_sha = ?, commit_source = 'deploy', commit_repository = ? WHERE id = ?",
        )
        .bind(sha)
        .bind(deploy.commit_repository.as_deref())
        .bind(release_id)
        .statement()
        .await?;
    }
    Ok(true)
}

/// A query on the transaction, in the dialect of the connection.
fn q<'t>(tx: &'t mut Transaction<'_>, pg: bool, template: &'static str) -> db::Query<'t> {
    tx.query(sql::query(template, pg))
}

/// The counters of a batch while its events go in.
struct BatchState<'a> {
    result: BatchResult,
    touched: Touched<'a>,
    hourly: BTreeMap<(i64, i64, String), i64>,
    pairs: Pairs<'a>,
    clients: IssueClients<'a>,
    terms: IssueTerms<'a>,
    /// The id of the newest event that the batch stored, or 0.
    newest_event: i64,
    /// The stored events of each issue before the batch.
    before: &'a StoredCounts,
    sampled: BTreeMap<SampledKey<'a>, i64>,
    /// The platform of the first new issue of each project. The batch writes them at the end, in the
    /// order of the project, so two batches do not lock each other.
    platforms: BTreeMap<i64, Platform>,
    now: DateTime<Utc>,
    /// The events of each group of `discarded_groups`, and the time of the newest one.
    discarded: BTreeMap<i64, (i64, String)>,
    /// The events of the last hour of each muted issue that needs them.
    windows: Windows,
    /// The muted issues whose row this transaction locked, on Postgres.
    locked: HashSet<i64>,
}

impl BatchState<'_> {
    /// The events with no details that the batch counted on the issue since `start` and did not write
    /// yet.
    fn sampled_since(&self, issue_id: i64, start: &str) -> i64 {
        self.sampled
            .range((issue_id, start.to_owned(), "", "")..)
            .take_while(|((id, ..), _)| *id == issue_id)
            .map(|(_, count)| count)
            .sum()
    }

    /// The events of the issue that the batch did not write to the hourly counts yet.
    fn not_in_hourly_counts(&self, issue_id: i64) -> i64 {
        self.hourly
            .iter()
            .filter(|((id, ..), _)| *id == issue_id)
            .map(|(_, count)| count)
            .sum()
    }

    /// The stored events of the issue and the key of the event in the minute, with the events of
    /// this batch.
    fn stored(&self, issue_id: i64, event: &NewEvent, minute: &str) -> i64 {
        self.result
            .stored
            .get(issue_id, event.key_id, minute)
            .max(self.before.get(issue_id, event.key_id, minute))
    }
}

async fn write_in_transaction(
    tx: &mut Transaction<'_>,
    pg: bool,
    events: &[NewEvent],
    rules: &[ThresholdRule],
    stored: &StoredCounts,
    now: &DateTime<Utc>,
) -> laravel::Result<BatchResult> {
    // The framework starts a deferred transaction. The batch takes the SQLite write lock now,
    // with the busy timeout, so a later write of the batch cannot fail with
    // SQLITE_BUSY_SNAPSHOT after a read.
    transaction::take_write_lock(tx).await?;

    let now_text = db_time(now);
    let mut state = BatchState {
        result: BatchResult::default(),
        touched: Touched::new(),
        hourly: BTreeMap::new(),
        pairs: Pairs::default(),
        clients: IssueClients::default(),
        terms: IssueTerms::default(),
        newest_event: 0,
        before: stored,
        sampled: BTreeMap::new(),
        platforms: BTreeMap::new(),
        now: *now,
        discarded: BTreeMap::new(),
        windows: Windows::new(),
        locked: HashSet::new(),
    };

    // The releases and the environments first, so the regression rule can compare the release
    // ids.
    ensure_releases(tx, pg, events, &now_text).await?;
    ensure_environments(tx, pg, events, &now_text).await?;

    for event in events {
        write_event(tx, pg, event, &now_text, &mut state).await?;
    }

    write_counts(tx, pg, &state).await?;
    let names = &mut state.result.stored.names;
    state.clients.write(tx, pg, &stored.names, names).await?;
    for (project_id, platform) in &state.platforms {
        set_platform(tx, pg, *project_id, *platform).await?;
    }
    discards::write_counts(tx, pg, &state.discarded).await?;

    if !rules.is_empty() {
        let fired = thresholds::thresholds(tx, pg, &state.touched, rules, now, &now_text).await?;
        state.result.threshold_signals = fired.len();
        let newest = store_fired(tx, pg, &fired, &mut state.terms).await?;
        state.newest_event = state.newest_event.max(newest);
    }
    // Last, because an event that fired a rule gets its row only now.
    let names = &mut state.result.stored.names;
    state.terms.write(tx, pg, &stored.names, names).await?;
    if state.newest_event > 0 {
        issue_terms::mark_newest(tx, pg, state.newest_event).await?;
    }

    Ok(state.result)
}

/// Adds each release of the batch that the project does not have yet.
async fn ensure_releases(
    tx: &mut Transaction<'_>,
    pg: bool,
    events: &[NewEvent],
    now_text: &str,
) -> laravel::Result<()> {
    let mut releases = HashSet::new();
    for event in events {
        if let Some(release) = &event.release
            && releases.insert((event.project_id, release.as_str()))
        {
            q(
                tx,
                pg,
                "INSERT INTO releases (project_id, version, created_at, updated_at) \
                 VALUES (?, ?, ?ts, ?ts) ON CONFLICT (project_id, version) DO NOTHING",
            )
            .bind(event.project_id)
            .bind(release.as_str())
            .bind(now_text)
            .bind(now_text)
            .statement()
            .await?;
        }
    }
    Ok(())
}

/// Adds each environment of the batch that the project does not have yet.
async fn ensure_environments(
    tx: &mut Transaction<'_>,
    pg: bool,
    events: &[NewEvent],
    now_text: &str,
) -> laravel::Result<()> {
    let mut environments = HashSet::new();
    for event in events {
        if let Some(environment) = &event.environment
            && environments.insert((event.project_id, environment.as_str()))
        {
            q(
                tx,
                pg,
                "INSERT INTO environments (project_id, name, is_hidden, created_at, updated_at) \
                 VALUES (?, ?, ?, ?ts, ?ts) ON CONFLICT (project_id, name) DO NOTHING",
            )
            .bind(event.project_id)
            .bind(environment.as_str())
            .bind(false)
            .bind(now_text)
            .bind(now_text)
            .statement()
            .await?;
        }
    }
    Ok(())
}

/// Stores each event that fired a threshold rule and has no row yet, so the alert links to an event
/// with its details. One event can fire two rules.
async fn store_fired<'a>(
    tx: &mut Transaction<'_>,
    pg: bool,
    fired: &[(i64, Counted<'a>)],
    terms: &mut IssueTerms<'a>,
) -> laravel::Result<i64> {
    let mut done = HashSet::new();
    let mut newest = 0;
    for (issue_id, counted) in fired {
        if counted.stored || !done.insert((counted.event.project_id, counted.event.event_id.as_str())) {
            continue;
        }
        newest = newest.max(insert_event(tx, pg, counted.event, *issue_id).await?);
        terms.add(counted.event.project_id, *issue_id, counted.event);
        q(
            tx,
            pg,
            "UPDATE issues SET times_sampled = times_sampled - 1 WHERE id = ?",
        )
        .bind(*issue_id)
        .update()
        .await?;
    }
    Ok(newest)
}

/// Writes one event: the duplicate check, the issue (new, updated or regressed), the event row
/// and its tags. When the issue is over its limit, the event gets no row, and it only counts. An event
/// that makes, opens or raises the issue always gets its row, because the alert and the activity link
/// to it. An event of a discarded group only counts on the group. The hourly counts and the filter
/// pairs wait in `state` until the end of the batch.
async fn write_event<'a>(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &'a NewEvent,
    now_text: &str,
    state: &mut BatchState<'a>,
) -> laravel::Result<()> {
    let in_database = q(tx, pg, "SELECT 1 FROM events WHERE project_id = ? AND event_id = ?uuid")
        .bind(event.project_id)
        .bind(event.event_id.as_str())
        .select_one()
        .await?
        .is_some();
    // The SDK can send an event again. A held record can have old and new events, and only the new
    // ones count.
    let new_events = event.new_events(in_database);
    state.result.duplicates += event.others.len() + 1 - new_events;
    if new_events == 0 {
        return Ok(());
    }
    let count = i64::try_from(new_events).unwrap_or(i64::MAX);

    // On Postgres, another writer can add the issue after the read of this batch and commit
    // first. The insert then adds no row, and the event counts on that issue.
    let issue = match find_issue(tx, pg, event).await? {
        Some(_) if discards::discard_page(tx, pg, event, count, state).await? => return Ok(()),
        Some(issue) => IssueOf::Existing(issue),
        None if discards::discard(tx, pg, event, count, state).await? => return Ok(()),
        None => match insert_issue(tx, pg, event, count, now_text).await? {
            Some(id) => IssueOf::New(id),
            None => IssueOf::Existing(
                find_issue(tx, pg, event)
                    .await?
                    .ok_or_else(|| laravel::Error::msg("the issue insert had a conflict, and no issue matches"))?,
            ),
        },
    };
    let issue = match issue {
        IssueOf::Existing(issue) if pg => IssueOf::Existing(mutes::lock(tx, issue, state).await?),
        issue => issue,
    };
    let minute = event.received_minute();
    let (issue_id, stored) = match issue {
        IssueOf::New(id) => {
            if let Some(platform) = event.project_platform {
                state.platforms.entry(event.project_id).or_insert(platform);
            }
            let signal = Signal {
                data: Some(level_data(event, None, None)),
                ..Signal::new(event.project_id, id, "new_issue", &event.event_id)
            };
            insert_signal(tx, pg, signal, now_text).await?;
            state.result.new_issues += 1;
            (id, true)
        }
        IssueOf::Existing(issue) => {
            let over_limit = event
                .issue_limit
                .is_some_and(|limit| state.stored(issue.id, event, &minute) >= limit);
            // The count of the users reads the stored events, so an event with no row cannot count
            // its user: the next event of the same user would count again.
            let new_user = !over_limit && is_new_user(tx, pg, event, issue.id, state).await?;
            let regression = issue.status == "resolved"
                && is_regression(
                    issue.resolved_in_release.as_deref(),
                    issue.resolved_in_next_release,
                    event.release.as_deref(),
                    release_ids(tx, pg, event, issue.resolved_in_release.as_deref()).await?,
                );
            let ended = match &issue.mute {
                Some(mute) if issue.status == "muted" => mute.ended_by(tx, pg, event, count, state).await?,
                _ => None,
            };
            let change = IssueChange {
                count,
                new_user,
                opens: match &ended {
                    Some(ended) => Some(Opens::Mute(&ended.mute)),
                    None => regression.then_some(Opens::Regression),
                },
            };
            let opened = update_issue(tx, pg, event, issue.id, change, now_text).await?;
            let ended = ended.filter(|_| opened);
            let regressed = opened && ended.is_none();
            let previous = if regressed {
                // The UPDATE gave the issue the level of this event.
                (severity(&event.level) > severity(&issue.level)).then_some(issue.level)
            } else {
                raise_level(tx, pg, event, &issue).await?
            };
            // One event writes one signal. The regression signal also carries the previous level. For
            // the alert rules, an issue whose mute ended comes back, as a regression does.
            if opened || previous.is_some() {
                let kind = if opened { "regression" } else { "escalation" };
                let signal = Signal {
                    data: Some(level_data(event, previous.as_deref(), ended.as_ref())),
                    ..Signal::new(event.project_id, issue.id, kind, &event.event_id)
                };
                insert_signal(tx, pg, signal, now_text).await?;
            }
            if regressed {
                let data = serde_json::json!({ "event_id": event.event_id, "release": event.release });
                insert_activity(tx, pg, issue.id, "regressed", &data, now_text).await?;
                state.result.regressions += 1;
            }
            if let Some(ended) = &ended {
                let mut data = ended.data();
                data["event_id"] = event.event_id.as_str().into();
                insert_activity(tx, pg, issue.id, "unmuted", &data, now_text).await?;
                state.result.ended_mutes += 1;
            }
            let changed = opened || previous.is_some();
            if let Some(previous) = previous {
                let data = serde_json::json!({ "from": previous, "to": event.level, "event_id": event.event_id });
                insert_activity(tx, pg, issue.id, "level_raised", &data, now_text).await?;
            }
            (issue.id, !over_limit || changed)
        }
    };

    if stored && !in_database {
        let row = insert_event(tx, pg, event, issue_id).await?;
        state.newest_event = state.newest_event.max(row);
        state.result.inserted += 1;
        if event.issue_limit.is_some() {
            let stored = state.stored(issue_id, event, &minute).saturating_add(1);
            state.result.stored.set(issue_id, event.key_id, minute, stored);
        }
    }
    let sampled = count - i64::from(stored && !in_database);
    if sampled > 0 {
        let environment = event.environment.as_deref().unwrap_or_default();
        *state
            .sampled
            .entry((issue_id, event.received_bucket(), event.level.as_str(), environment))
            .or_default() += sampled;
        state.result.sampled += usize::try_from(sampled).unwrap_or(usize::MAX);
    }

    *state
        .hourly
        .entry((issue_id, event.project_id, event.received_hour.clone()))
        .or_default() += count;
    state
        .touched
        .entry((event.project_id, issue_id))
        .or_default()
        .push(Counted {
            event,
            stored: stored || in_database,
        });
    state.pairs.add(event.project_id, issue_id, event);
    state.clients.add(event.project_id, issue_id, event);
    // The search finds what the stored events have, as the tag filter did.
    if stored && !in_database {
        state.terms.add(event.project_id, issue_id, event);
    }
    Ok(())
}

/// Stores the event with its tags and returns the id of its row.
async fn insert_event(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent, issue_id: i64) -> laravel::Result<i64> {
    let event_row = q(
        tx,
        pg,
        "INSERT INTO events (project_id, issue_id, event_id, received_at, occurred_at, \
         environment, \"release\", level, platform, user_id, payload, payload_size, browser, os, device) \
         VALUES (?, ?, ?uuid, ?ts, ?ts, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT (project_id, event_id) DO NOTHING RETURNING id",
    )
    .bind(event.project_id)
    .bind(issue_id)
    .bind(event.event_id.as_str())
    .bind(event.received_at.as_str())
    .bind(event.occurred_at.as_deref())
    .bind(event.environment.as_deref())
    .bind(event.release.as_deref())
    .bind(event.level.as_str())
    .bind(event.platform.as_deref())
    .bind(event.user_id.as_deref())
    .bind(event.payload.as_slice())
    .bind(event.payload_size)
    .bind(event.client.browser.as_deref())
    .bind(event.client.os.as_deref())
    .bind(event.client.device.as_deref())
    .insert_returning()
    .await?
    // On Postgres, another writer stored the same event after the duplicate check. The issue
    // already counts this event, so the batch rolls back. The error is not a database error, so
    // the worker keeps the batch and tries again, and the next duplicate check finds the event.
    .ok_or_else(|| laravel::Error::msg("another writer stored the same event first"))?;
    let event_row_id: i64 = event_row.try_get(0)?;

    for chunk in event.tags.chunks(TAG_ROWS) {
        let mut insert = q(tx, pg, TAG_INSERTS[chunk.len() - 1]);
        for (key, value) in chunk {
            insert = insert
                .bind(event_row_id)
                .bind(event.project_id)
                .bind(issue_id)
                .bind(key.as_str())
                .bind(value.as_str());
        }
        insert.statement().await?;
    }
    Ok(event_row_id)
}

/// The issue of an event: an issue that this event made, or an issue that was there.
enum IssueOf {
    New(i64),
    Existing(IssueState),
}

/// The most tag rows of one INSERT. Each row has 5 parameters, so one INSERT has at most 500:
/// below the limit of old SQLite builds (999) and of Postgres (65,535).
const TAG_ROWS: usize = 100;

/// The tag INSERT for 1 to `TAG_ROWS` rows. `sql::query` keeps a converted copy of each one.
static TAG_INSERTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    (1..=TAG_ROWS)
        .map(|rows| {
            let values = vec!["(?, ?, ?, ?, ?)"; rows].join(", ");
            let sql =
                format!("INSERT INTO event_tags (event_id, project_id, issue_id, \"key\", \"value\") VALUES {values}");
            &*Box::leak(sql.into_boxed_str())
        })
        .collect()
});

/// Writes the hourly counts, the counts of the events with no details and the issue filter pairs of
/// the batch.
async fn write_counts(tx: &mut Transaction<'_>, pg: bool, state: &BatchState<'_>) -> laravel::Result<()> {
    for ((issue_id, project_id, hour), count) in &state.hourly {
        q(
            tx,
            pg,
            "INSERT INTO issue_hourly_counts (issue_id, project_id, hour, count) \
             VALUES (?, ?, ?ts, ?) ON CONFLICT (issue_id, hour) \
             DO UPDATE SET count = issue_hourly_counts.count + excluded.count",
        )
        .bind(*issue_id)
        .bind(*project_id)
        .bind(hour.as_str())
        .bind(*count)
        .statement()
        .await?;
    }

    for ((issue_id, bucket, level, environment), count) in &state.sampled {
        q(
            tx,
            pg,
            "INSERT INTO issue_sampled_counts (issue_id, bucket, level, environment, count) \
             VALUES (?, ?ts, ?, ?, ?) ON CONFLICT (issue_id, bucket, level, environment) \
             DO UPDATE SET count = issue_sampled_counts.count + excluded.count",
        )
        .bind(*issue_id)
        .bind(bucket.as_str())
        .bind(*level)
        .bind(*environment)
        .bind(*count)
        .statement()
        .await?;
        q(
            tx,
            pg,
            "UPDATE issues SET times_sampled = times_sampled + ? WHERE id = ?",
        )
        .bind(*count)
        .bind(*issue_id)
        .update()
        .await?;
    }

    insert_pairs(tx, pg, &ENVIRONMENT_PAIRS, &state.pairs.environments).await?;
    insert_pairs(tx, pg, &RELEASE_PAIRS, &state.pairs.releases).await?;
    Ok(())
}

/// The most environments of an issue. A browser key is public, so a person can send a new name with
/// each event. The names that the issue has stay.
pub const MAX_ISSUE_ENVIRONMENTS: i64 = 100;

/// The most releases of an issue. A browser key is public, so a person can send a new release with
/// each event. At the limit, a new release takes the place of an old one. A release with a deploy or
/// a source map stays. The oldest `OLDEST_ISSUE_RELEASES` of the issue stay, so such events cannot
/// remove the releases that the issue had. Of the other ones, the oldest goes, so the releases of
/// today stay.
pub const MAX_ISSUE_RELEASES: i64 = 1000;
const OLDEST_ISSUE_RELEASES: i64 = MAX_ISSUE_RELEASES / 2;

/// The statements of one pair table of the filters.
struct PairTable {
    insert: &'static str,
    count: &'static str,
    most: i64,
    /// Deletes one older row of an issue that has more than `most`, and the number of its oldest rows
    /// that stay. The statement binds the issue, the issue, the number of rows, the number of the
    /// oldest rows and the new value.
    trim_older: Option<(&'static str, i64)>,
    /// Deletes the new row, when `trim_older` deletes none. It binds the issue and the new value.
    trim_new: &'static str,
}

const ENVIRONMENT_PAIRS: PairTable = PairTable {
    insert: "INSERT INTO issue_environments (project_id, issue_id, environment) VALUES (?, ?, ?) \
             ON CONFLICT (issue_id, environment) DO NOTHING",
    count: "SELECT COUNT(*) FROM issue_environments WHERE issue_id = ?",
    most: MAX_ISSUE_ENVIRONMENTS,
    trim_older: None,
    trim_new: "DELETE FROM issue_environments WHERE issue_id = ? AND environment = ?",
};

const RELEASE_PAIRS: PairTable = PairTable {
    insert: "INSERT INTO issue_releases (project_id, issue_id, \"release\") VALUES (?, ?, ?) \
             ON CONFLICT (issue_id, \"release\") DO NOTHING",
    count: "SELECT COUNT(*) FROM issue_releases WHERE issue_id = ?",
    most: MAX_ISSUE_RELEASES,
    // `releases.id` gives the age of a release. The inner query takes all the releases of the issue
    // but the oldest ones, and the outer query takes the oldest of those that can go. The age is a
    // subquery for each row: with a join, Postgres reads all the releases of the database.
    trim_older: Some((
        "DELETE FROM issue_releases WHERE issue_id = ? AND \"release\" = (\
           SELECT later.\"release\" FROM (\
             SELECT pair.\"release\", (SELECT known.id FROM releases known \
               WHERE known.project_id = pair.project_id AND known.version = pair.\"release\") AS release_id \
             FROM issue_releases pair WHERE pair.issue_id = ? \
             ORDER BY 2 NULLS FIRST, 1 LIMIT ? OFFSET ?) later \
           WHERE later.\"release\" <> ? \
           AND NOT EXISTS (SELECT 1 FROM deploys WHERE deploys.release_id = later.release_id) \
           AND NOT EXISTS (SELECT 1 FROM source_maps WHERE source_maps.release_id = later.release_id) \
           ORDER BY later.release_id NULLS FIRST, later.\"release\" LIMIT 1)",
        OLDEST_ISSUE_RELEASES,
    )),
    trim_new: "DELETE FROM issue_releases WHERE issue_id = ? AND \"release\" = ? \
               AND NOT EXISTS (SELECT 1 FROM releases known \
                 WHERE known.project_id = issue_releases.project_id AND known.version = issue_releases.\"release\" \
                 AND (EXISTS (SELECT 1 FROM deploys WHERE deploys.release_id = known.id) \
                   OR EXISTS (SELECT 1 FROM source_maps WHERE source_maps.release_id = known.id)))",
};

/// Inserts the pairs that the table does not have. Most batches add none, so only a new pair counts
/// the rows of its issue.
async fn insert_pairs(
    tx: &mut Transaction<'_>,
    pg: bool,
    table: &PairTable,
    rows: &BTreeSet<(i64, i64, &str)>,
) -> laravel::Result<()> {
    for (issue_id, project_id, value) in rows {
        let added = q(tx, pg, table.insert)
            .bind(*project_id)
            .bind(*issue_id)
            .bind(*value)
            .update()
            .await?;
        if added == 0 {
            continue;
        }

        let count = q(tx, pg, table.count)
            .bind(*issue_id)
            .scalar::<i64>()
            .await?
            .unwrap_or_default();
        if count <= table.most {
            continue;
        }

        if let Some((sql, oldest)) = table.trim_older {
            let deleted = q(tx, pg, sql)
                .bind(*issue_id)
                .bind(*issue_id)
                .bind(count)
                .bind(oldest)
                .bind(*value)
                .delete()
                .await?;
            if deleted > 0 {
                continue;
            }
        }
        q(tx, pg, table.trim_new).bind(*issue_id).bind(*value).delete().await?;
    }
    Ok(())
}

fn issue_state(row: &Row) -> laravel::Result<IssueState> {
    Ok(IssueState {
        id: row.try_get(0)?,
        status: row.try_get(1)?,
        resolved_in_release: row.try_get(2)?,
        resolved_in_next_release: row.try_get(3)?,
        level: row.try_get(4)?,
        mute: Mute::read(row, row.try_get(0)?, 5)?,
    })
}

/// The query that asks if an issue saw a user before. It reads one entry of the index of
/// `(project_id, user_id, issue_id)`: the first one from this user and issue. It runs for each event
/// with a user.
///
/// `user_id = ? AND issue_id = ?` is not enough for Postgres. When one user has nearly all the events,
/// the plan of the prepared statement expects a match in the first rows, and it reads the table. For an
/// issue that did not see the user, that is the full table. The order makes the index the only cheap
/// plan.
pub const ISSUE_SAW_USER: &str = "SELECT user_id, issue_id FROM events \
     WHERE project_id = ? AND (user_id, issue_id) >= (?, ?) ORDER BY user_id, issue_id LIMIT 1";

/// True when a stored event of the issue has the user. In each collation of the database, no entry
/// comes between the values and an entry with the same bytes. So the first entry is that one, or the
/// index has none. A row with no user is never `>=`.
async fn issue_saw_user(
    tx: &mut Transaction<'_>,
    pg: bool,
    project_id: i64,
    user_id: &str,
    issue_id: i64,
) -> laravel::Result<bool> {
    let first = q(tx, pg, ISSUE_SAW_USER)
        .bind(project_id)
        .bind(user_id)
        .bind(issue_id)
        .select_one()
        .await?;

    Ok(match first {
        Some(row) => row.try_get::<String>(0)? == user_id && row.try_get::<i64>(1)? == issue_id,
        None => false,
    })
}

/// True when the issue did not have the user of the event. The key of a user is its id, else its
/// username, else its email (`UserValues`). `issue_terms` has the key of each event since it exists. An
/// older event has only its id, in `events`.
async fn is_new_user(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    issue_id: i64,
    state: &BatchState<'_>,
) -> laravel::Result<bool> {
    if let Some(key) = &event.search.users.key
        && !state
            .terms
            .is_new_user(tx, pg, &state.before.names, issue_id, key, &event.received_day())
            .await?
    {
        return Ok(false);
    }

    match &event.user_id {
        Some(user_id) => Ok(!issue_saw_user(tx, pg, event.project_id, user_id, issue_id).await?),
        None => Ok(event.search.users.key.is_some()),
    }
}

/// The query that finds an issue by its fingerprint. It reads the unique index of
/// `(project_id, fingerprint)`.
pub const ISSUE_BY_FINGERPRINT: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release, level, \
     mute_condition, mute_target, mute_baseline, mute_usual, muted_at, times_seen \
     FROM issues WHERE project_id = ? AND fingerprint = ?";

/// The query that locks a muted issue and reads its state again, on Postgres.
const LOCK_ISSUE: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release, level, \
     mute_condition, mute_target, mute_baseline, mute_usual, muted_at, times_seen \
     FROM issues WHERE id = ? FOR NO KEY UPDATE";

/// The query that finds an issue by its secondary hash. It reads the index of
/// `(project_id, secondary_hash)`.
pub const ISSUE_BY_SECONDARY_HASH: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release, level, \
     mute_condition, mute_target, mute_baseline, mute_usual, muted_at, times_seen \
     FROM issues WHERE project_id = ? AND secondary_hash = ? ORDER BY id LIMIT 1";

/// The issue of the event: the issue with the fingerprint, else the issue with the secondary hash,
/// else the issue from before the rules of today.
async fn find_issue(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<IssueState>> {
    match issue_by_hashes(tx, pg, event).await? {
        None => old_issues::adopt(tx, pg, event).await,
        issue => Ok(issue),
    }
}

async fn issue_by_hashes(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<IssueState>> {
    let mut row = issue_by_fingerprint(tx, pg, event.project_id, &event.fingerprint).await?;
    if row.is_none()
        && let Some(secondary) = event.secondary_hash.as_deref()
    {
        row = issue_by_secondary_hash(tx, pg, event.project_id, secondary).await?;
    }
    row.as_ref().map(issue_state).transpose()
}

async fn issue_by_fingerprint(
    tx: &mut Transaction<'_>,
    pg: bool,
    project_id: i64,
    fingerprint: &str,
) -> laravel::Result<Option<Row>> {
    q(tx, pg, ISSUE_BY_FINGERPRINT)
        .bind(project_id)
        .bind(fingerprint)
        .select_one()
        .await
}

async fn issue_by_secondary_hash(
    tx: &mut Transaction<'_>,
    pg: bool,
    project_id: i64,
    secondary_hash: &str,
) -> laravel::Result<Option<Row>> {
    q(tx, pg, ISSUE_BY_SECONDARY_HASH)
        .bind(project_id)
        .bind(secondary_hash)
        .select_one()
        .await
}

/// Adds the issue of the event. Returns None when the project already has an issue with the
/// fingerprint: on Postgres, another writer can add it after the read of this batch.
async fn insert_issue(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    count: i64,
    now: &str,
) -> laravel::Result<Option<i64>> {
    let row = q(
        tx,
        pg,
        "INSERT INTO issues (project_id, fingerprint, secondary_hash, grouping_version, title, \
         culprit, level, platform, status, is_regression, first_seen, last_seen, times_seen, \
         users_seen, first_release, last_release, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'unresolved', ?, ?ts, ?ts, ?, ?, ?, ?, ?ts, ?ts) \
         ON CONFLICT (project_id, fingerprint) DO NOTHING RETURNING id",
    )
    .bind(event.project_id)
    .bind(event.fingerprint.as_str())
    .bind(event.secondary_hash.as_deref())
    .bind(event.version().number())
    .bind(event.title.as_str())
    .bind(event.culprit.as_deref())
    .bind(event.level.as_str())
    .bind(event.platform.as_deref())
    .bind(false)
    .bind(event.received_at.as_str())
    .bind(event.received_at.as_str())
    .bind(count)
    .bind(i64::from(event.user_id.is_some() || event.search.users.key.is_some()))
    .bind(event.release.as_deref())
    .bind(event.release.as_deref())
    .bind(now)
    .bind(now)
    .insert_returning()
    .await?;
    row.map(|row| row.try_get(0)).transpose()
}

/// Gives the project the platform of its first event. It keeps a platform that is there, so a choice
/// of a person stays. `updated_at` does not change, because the key cache has no platform.
async fn set_platform(tx: &mut Transaction<'_>, pg: bool, project_id: i64, platform: Platform) -> laravel::Result<()> {
    q(
        tx,
        pg,
        "UPDATE projects SET platform = ? WHERE id = ? AND platform IS NULL",
    )
    .bind(platform.as_str())
    .bind(project_id)
    .update()
    .await?;

    Ok(())
}

/// What an event changes on its issue.
#[derive(Debug, Clone, Copy)]
struct IssueChange<'a> {
    /// The events to add to `times_seen`.
    count: i64,
    /// The event has a user that the issue did not have.
    new_user: bool,
    opens: Option<Opens<'a>>,
}

/// Why an event opens its issue.
#[derive(Debug, Clone, Copy)]
enum Opens<'a> {
    /// The event comes after the fix of a resolved issue.
    Regression,
    /// The event reaches the count that ends the mute.
    Mute(&'a Mute),
}

/// Counts the event on the issue. For a regression of an issue that is still `resolved`, it also
/// opens the issue again and sets its level to the level of the event. A resolve then clears a level
/// that one wrong event raised. For the end of a mute that did not change, it opens the issue and
/// removes the mute. The status guards keep a status and a mute that a user set after the issue read.
/// Returns true when the issue opened.
async fn update_issue(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    issue_id: i64,
    change: IssueChange<'_>,
    now: &str,
) -> laravel::Result<bool> {
    let IssueChange { count, new_user, opens } = change;
    if let Some(Opens::Mute(mute)) = opens {
        let opened = q(
            tx,
            pg,
            "UPDATE issues SET \
             last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
             times_seen = times_seen + ?, users_seen = users_seen + ?, \
             last_release = COALESCE(?, last_release), updated_at = ?ts, status = 'unresolved', \
             mute_condition = NULL, mute_target = NULL, mute_baseline = NULL, mute_usual = NULL, muted_at = NULL \
             WHERE id = ? AND status = 'muted' AND mute_condition = ? AND mute_target = ? AND mute_baseline = ?",
        )
        .bind(event.received_at.as_str())
        .bind(event.received_at.as_str())
        .bind(count)
        .bind(i64::from(new_user))
        .bind(event.release.as_deref())
        .bind(now)
        .bind(issue_id)
        .bind(mute.condition.as_str())
        .bind(mute.target)
        .bind(mute.baseline)
        .update()
        .await?;
        if opened > 0 {
            return Ok(true);
        }
    }
    if matches!(opens, Some(Opens::Regression)) {
        let regressed = q(
            tx,
            pg,
            "UPDATE issues SET \
             last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
             times_seen = times_seen + ?, users_seen = users_seen + ?, \
             last_release = COALESCE(?, last_release), updated_at = ?ts, \
             status = 'unresolved', resolved_at = NULL, is_regression = ?, regressed_at = ?ts, level = ? \
             WHERE id = ? AND status = 'resolved'",
        )
        .bind(event.received_at.as_str())
        .bind(event.received_at.as_str())
        .bind(count)
        .bind(i64::from(new_user))
        .bind(event.release.as_deref())
        .bind(now)
        .bind(true)
        .bind(now)
        .bind(event.level.as_str())
        .bind(issue_id)
        .update()
        .await?;
        if regressed > 0 {
            return Ok(true);
        }
    }
    q(
        tx,
        pg,
        "UPDATE issues SET \
         last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
         times_seen = times_seen + ?, users_seen = users_seen + ?, \
         last_release = COALESCE(?, last_release), updated_at = ?ts \
         WHERE id = ?",
    )
    .bind(event.received_at.as_str())
    .bind(event.received_at.as_str())
    .bind(count)
    .bind(i64::from(new_user))
    .bind(event.release.as_deref())
    .bind(now)
    .bind(issue_id)
    .update()
    .await?;
    Ok(false)
}

/// Raises the level of the issue to the level of the event when the event is more severe. Returns
/// the level before the rise, or None when the level stays.
///
/// The level of a resolved issue stays: a late event of an old release does not open the issue, so
/// it sends no alert. If the rise is stored here, the later regression is not a rise, and a rule
/// with a minimum level loses that alert.
///
/// Call it after `update_issue`. On Postgres, that UPDATE locks the row, so the read here sees the
/// level that another writer committed, and only one writer reports each rise.
async fn raise_level(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    issue: &IssueState,
) -> laravel::Result<Option<String>> {
    if severity(&event.level) <= severity(&issue.level) {
        return Ok(None);
    }

    let Some(row) = q(tx, pg, "SELECT level, status FROM issues WHERE id = ?")
        .bind(issue.id)
        .select_one()
        .await?
    else {
        return Ok(None);
    };
    let (current, status): (String, String) = (row.try_get(0)?, row.try_get(1)?);
    if status == "resolved" || severity(&event.level) <= severity(&current) {
        return Ok(None);
    }

    q(tx, pg, "UPDATE issues SET level = ? WHERE id = ?")
        .bind(event.level.as_str())
        .bind(issue.id)
        .update()
        .await?;
    Ok(Some(current))
}

/// Raises the level of an issue in its own transaction, when the worker read `read_level` before.
/// Returns the level before the rise. The tests use it to show the second read: a level that
/// another writer stored after the first read stays.
pub async fn raise_on_issue(event: &NewEvent, issue_id: i64, read_level: &str) -> laravel::Result<Option<String>> {
    let (connection, pg) = connection()?;
    let issue = IssueState {
        id: issue_id,
        status: "unresolved".to_owned(),
        resolved_in_release: None,
        resolved_in_next_release: false,
        level: read_level.to_owned(),
        mute: None,
    };
    connection
        .transaction(async |tx| raise_level(tx, pg, event, &issue).await)
        .await
}

/// Counts one event on an issue in its own transaction, with the regression rule already
/// decided. Returns true when the issue regressed. The tests use it to show the status guard of
/// the regression UPDATE: a status that a user set after the read stays.
pub async fn count_on_issue(event: &NewEvent, issue_id: i64, regression: bool, now: &str) -> laravel::Result<bool> {
    let change = IssueChange {
        count: 1,
        new_user: false,
        opens: regression.then_some(Opens::Regression),
    };
    let (connection, pg) = connection()?;
    connection
        .transaction(async |tx| update_issue(tx, pg, event, issue_id, change, now).await)
        .await
}

/// The `releases.id` of the event release and of the resolved release.
async fn release_ids(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    resolved: Option<&str>,
) -> laravel::Result<Option<(Option<i64>, Option<i64>)>> {
    let (Some(release), Some(resolved)) = (&event.release, resolved) else {
        return Ok(None);
    };
    let mut ids = [None, None];
    for (index, version) in [release.as_str(), resolved].into_iter().enumerate() {
        ids[index] = q(tx, pg, "SELECT id FROM releases WHERE project_id = ? AND version = ?")
            .bind(event.project_id)
            .bind(version)
            .scalar::<i64>()
            .await?;
    }
    Ok(Some((ids[0], ids[1])))
}

/// One row of the activity of the issue, with no user, because the ingest changed the issue:
///
/// - `regressed`: the event opened the issue again. The data has `event_id` and `release`.
/// - `level_raised`: the event raised the level. The data has `from`, `to` and `event_id`.
async fn insert_activity(
    tx: &mut Transaction<'_>,
    pg: bool,
    issue_id: i64,
    kind: &'static str,
    data: &serde_json::Value,
    now: &str,
) -> laravel::Result<()> {
    q(
        tx,
        pg,
        "INSERT INTO issue_activity (issue_id, user_id, type, data, created_at) VALUES (?, NULL, ?, ?json, ?ts)",
    )
    .bind(issue_id)
    .bind(kind)
    .bind(data.to_string())
    .bind(now)
    .statement()
    .await?;
    Ok(())
}

async fn insert_signal(tx: &mut Transaction<'_>, pg: bool, signal: Signal<'_>, now: &str) -> laravel::Result<()> {
    q(
        tx,
        pg,
        "INSERT INTO issue_signals (project_id, issue_id, kind, event_id, alert_rule_id, data, created_at, attempts) \
         VALUES (?, ?, ?, ?uuid, ?, ?json, ?ts, 0)",
    )
    .bind(signal.project_id)
    .bind(signal.issue_id)
    .bind(signal.kind)
    .bind(signal.event_id)
    .bind(signal.alert_rule_id)
    .bind(signal.data)
    .bind(now)
    .statement()
    .await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn event(environment: Option<&str>, release: Option<&str>) -> NewEvent {
        NewEvent {
            project_id: 1,
            event_id: String::new(),
            received_at: String::new(),
            received_hour: String::new(),
            occurred_at: None,
            environment: environment.map(str::to_owned),
            release: release.map(str::to_owned),
            level: "error".to_owned(),
            platform: None,
            project_platform: None,
            user_id: None,
            client: ClientNames::default(),
            search: SearchValues::default(),
            payload: Vec::new(),
            payload_size: 0,
            tags: Vec::new(),
            fingerprint: String::new(),
            secondary_hash: None,
            version_2: None,
            old: None,
            title: String::new(),
            culprit: None,
            key_id: 1,
            browser: false,
            others: Vec::new(),
            known: false,
            known_others: 0,
            issue_limit: None,
        }
    }

    #[test]
    fn the_stored_counts_keep_two_minutes_of_each_key() {
        let mut counts = StoredCounts::default();
        let batch = |minute: &str, count| {
            let mut batch = StoredCounts::default();
            batch.set(1, 1, minute.to_owned(), count);
            batch
        };
        counts.add(batch("10:01", 5));
        assert_eq!(counts.get(1, 1, "10:00"), 0);
        // The late record of the minute before does not replace the newest minute.
        counts.add(batch("10:00", 3));
        assert_eq!(counts.get(1, 1, "10:01"), 5);
        assert_eq!(counts.get(1, 1, "10:00"), 3);
        assert_eq!(counts.get(1, 2, "10:01"), 0, "another key");
        assert_eq!(counts.get(2, 1, "10:01"), 0, "another issue");

        counts.add(batch("10:02", 1));
        assert_eq!(counts.get(1, 1, "10:01"), 5);
        assert_eq!(
            counts.get(1, 1, "10:00"),
            i64::MAX,
            "the count is gone, so no more events"
        );
        counts.add(batch("10:00", 9));
        assert_eq!(counts.get(1, 1, "10:01"), 5);
        assert_eq!(counts.get(1, 1, "10:03"), 0);
    }

    #[test]
    fn a_batch_has_one_pair_for_each_distinct_value_of_an_issue() {
        // 500 events over 30 issues, with 2 environments and 3 releases.
        let events: Vec<NewEvent> = (0..500)
            .map(|index| {
                event(
                    Some(["production", "staging"][index % 2]),
                    Some(["1.0", "1.1", "1.2"][index % 3]),
                )
            })
            .collect();
        let mut pairs = Pairs::default();
        for (index, event) in events.iter().enumerate() {
            pairs.add(1, (index % 30) as i64, event);
        }
        // index % 30 sets index % 2 and index % 3, so each issue has one environment and one
        // release: 30 statements for each table.
        assert_eq!(pairs.environments.len(), 30);
        assert_eq!(pairs.releases.len(), 30);

        // A null value adds no pair.
        let mut pairs = Pairs::default();
        let bare = event(None, None);
        pairs.add(1, 1, &bare);
        assert!(pairs.environments.is_empty());
        assert!(pairs.releases.is_empty());
    }

    #[test]
    fn the_regression_rule_with_no_release() {
        // Resolved with no release: each event is a regression.
        assert!(is_regression(None, false, None, None));
        assert!(is_regression(None, false, Some("1.0"), None));
    }

    #[test]
    fn the_regression_rule_of_resolve_in_the_next_release() {
        // Resolved in the next release after 1.0: an event of 1.0 or with no release is not.
        assert!(!is_regression(Some("1.0"), true, Some("1.0"), None));
        assert!(!is_regression(Some("1.0"), true, None, None));
        // A release first seen after 1.0 is a regression. An older release is not.
        assert!(is_regression(Some("1.0"), true, Some("1.1"), Some((Some(5), Some(3)))));
        assert!(!is_regression(Some("1.0"), true, Some("0.9"), Some((Some(2), Some(3)))));
        // 1.0 is not in the table: another release is a regression.
        assert!(is_regression(Some("1.0"), true, Some("1.1"), Some((Some(5), None))));
    }

    #[test]
    fn the_regression_rule_of_resolve_in_a_release() {
        // Resolved in 1.2: an event of 1.2 is a regression, because 1.2 has the fix.
        assert!(is_regression(Some("1.2"), false, Some("1.2"), Some((Some(7), Some(7)))));
        // A release first seen after 1.2 is a regression. An older release is not.
        assert!(is_regression(Some("1.2"), false, Some("1.3"), Some((Some(8), Some(7)))));
        assert!(!is_regression(
            Some("1.2"),
            false,
            Some("1.1"),
            Some((Some(6), Some(7)))
        ));
        // 1.2 is not in the table yet: no event came from it, so 1.1 is older.
        assert!(!is_regression(Some("1.2"), false, Some("1.1"), Some((Some(6), None))));
        // An event with no release is not a regression.
        assert!(!is_regression(Some("1.2"), false, None, None));
    }
}
