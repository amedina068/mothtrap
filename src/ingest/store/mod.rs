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

pub mod error;
mod load;
pub mod schema;
pub mod source_maps;
pub mod sql;
mod thresholds;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use chrono::{DateTime, Utc};
pub use ingest_core::grouping::{Bridge, BridgeForm, Legacy};
use laravel::db::{self, Connection, Driver, Row, Transaction};

pub use crate::ingest::store::error::{Backend, RefusedReason, WriteError};
pub use crate::ingest::store::load::{
    KeyRow, ProjectRow, Stamp, ThresholdRule, load_keys, load_projects, load_stamp, load_threshold_rules, ping,
    project_name, touch_key,
};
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
    pub user_id: Option<String>,
    pub payload: Vec<u8>,
    pub payload_size: i64,
    pub tags: Vec<(String, String)>,
    pub fingerprint: String,
    pub secondary_hash: Option<String>,
    /// The hashes of v0.3.3 when they differ: the event has a PHP 8.4 closure name. The worker
    /// finds the issue that v0.3.3 made with them and gives it the new fingerprint. Remove this
    /// fallback in v0.5 (`docs/event-model.md`, "PHP 8.4 closure names").
    pub legacy: Option<Legacy>,
    /// The hashes of the other naming form of PHP frames: rollbar-php or a Mothtrap SDK. The
    /// worker finds the issue of the other SDK with them during the migration window
    /// (`docs/event-model.md`, "Migration bridge").
    pub bridge: Option<Bridge>,
    pub grouping_version: i64,
    pub title: String,
    pub culprit: Option<String>,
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
    /// The events that the database already had (the same project and event id). The worker
    /// drops them.
    pub duplicates: usize,
    pub new_issues: usize,
    pub regressions: usize,
    pub threshold_signals: usize,
}

/// The state of an issue that the regression rule reads.
struct IssueState {
    id: i64,
    status: String,
    resolved_in_release: Option<String>,
    resolved_in_next_release: bool,
}

/// The issues of a batch: (project id, issue id) and the id of the last event. The threshold
/// rules read them.
type Touched = BTreeMap<(i64, i64), String>;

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
/// the signals. The error has a class (`WriteError`), so the worker can drop an event that the
/// database refuses.
pub async fn write_batch(
    events: &[NewEvent],
    rules: &[ThresholdRule],
    now: &DateTime<Utc>,
) -> Result<BatchResult, WriteError> {
    let result = async {
        let (connection, pg) = connection()?;
        connection
            .transaction(async |tx| write_in_transaction(tx, pg, events, rules, now).await)
            .await
    }
    .await;
    result.map_err(|error| WriteError::classify(backend(), error))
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
    touched: Touched,
    hourly: BTreeMap<(i64, i64, String), i64>,
    pairs: Pairs<'a>,
}

async fn write_in_transaction(
    tx: &mut Transaction<'_>,
    pg: bool,
    events: &[NewEvent],
    rules: &[ThresholdRule],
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
    };

    // The releases and the environments first, so the regression rule can compare the release
    // ids.
    ensure_releases(tx, pg, events, &now_text).await?;
    ensure_environments(tx, pg, events, &now_text).await?;

    for event in events {
        write_event(tx, pg, event, &now_text, &mut state).await?;
    }

    write_counts(tx, pg, &state).await?;

    let mut result = state.result;
    if !rules.is_empty() {
        result.threshold_signals = thresholds::thresholds(tx, pg, &state.touched, rules, now, &now_text).await?;
    }

    Ok(result)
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

/// Writes one event: the duplicate check, the issue (new, updated or regressed), the event row
/// and its tags. The hourly counts and the filter pairs wait in `state` until the end of the
/// batch.
async fn write_event<'a>(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &'a NewEvent,
    now_text: &str,
    state: &mut BatchState<'a>,
) -> laravel::Result<()> {
    let duplicate = q(tx, pg, "SELECT 1 FROM events WHERE project_id = ? AND event_id = ?uuid")
        .bind(event.project_id)
        .bind(event.event_id.as_str())
        .select_one()
        .await?
        .is_some();
    if duplicate {
        state.result.duplicates += 1;
        return Ok(());
    }

    // On Postgres, another writer can add the issue after the read of this batch and commit
    // first. The insert then adds no row, and the event counts on that issue.
    let issue = match find_issue(tx, pg, event).await? {
        Some(issue) => IssueOf::Existing(issue),
        None => match insert_issue(tx, pg, event, now_text).await? {
            Some(id) => IssueOf::New(id),
            None => IssueOf::Existing(
                find_issue(tx, pg, event)
                    .await?
                    .ok_or_else(|| laravel::Error::msg("the issue insert had a conflict, and no issue matches"))?,
            ),
        },
    };
    let issue_id = match issue {
        IssueOf::New(id) => {
            let signal = Signal::new(event.project_id, id, "new_issue", &event.event_id);
            insert_signal(tx, pg, signal, now_text).await?;
            state.result.new_issues += 1;
            id
        }
        IssueOf::Existing(issue) => {
            let new_user = match &event.user_id {
                Some(user_id) => q(
                    tx,
                    pg,
                    "SELECT 1 FROM events WHERE project_id = ? AND user_id = ? AND issue_id = ? LIMIT 1",
                )
                .bind(event.project_id)
                .bind(user_id.as_str())
                .bind(issue.id)
                .select_one()
                .await?
                .is_none(),
                None => false,
            };
            let regression = issue.status == "resolved"
                && is_regression(
                    issue.resolved_in_release.as_deref(),
                    issue.resolved_in_next_release,
                    event.release.as_deref(),
                    release_ids(tx, pg, event, issue.resolved_in_release.as_deref()).await?,
                );
            let regressed = update_issue(tx, pg, event, issue.id, new_user, regression, now_text).await?;
            if regressed {
                let signal = Signal::new(event.project_id, issue.id, "regression", &event.event_id);
                insert_signal(tx, pg, signal, now_text).await?;
                insert_regression_activity(tx, pg, issue.id, event, now_text).await?;
                state.result.regressions += 1;
            }
            issue.id
        }
    };

    let event_row = q(
        tx,
        pg,
        "INSERT INTO events (project_id, issue_id, event_id, received_at, occurred_at, \
         environment, \"release\", level, platform, user_id, payload, payload_size) \
         VALUES (?, ?, ?uuid, ?ts, ?ts, ?, ?, ?, ?, ?, ?, ?) \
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

    *state
        .hourly
        .entry((issue_id, event.project_id, event.received_hour.clone()))
        .or_default() += 1;
    state
        .touched
        .insert((event.project_id, issue_id), event.event_id.clone());
    state.pairs.add(event.project_id, issue_id, event);
    state.result.inserted += 1;
    Ok(())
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

/// Writes the hourly counts and the issue filter pairs of the batch.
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

    insert_pairs(
        tx,
        pg,
        "INSERT INTO issue_environments (project_id, issue_id, environment) \
         VALUES (?, ?, ?) ON CONFLICT (issue_id, environment) DO NOTHING",
        &state.pairs.environments,
    )
    .await?;
    insert_pairs(
        tx,
        pg,
        "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
         VALUES (?, ?, ?) ON CONFLICT (issue_id, \"release\") DO NOTHING",
        &state.pairs.releases,
    )
    .await?;
    Ok(())
}

/// Writes each pair one time. A pair that the table has already is a probe of the primary key,
/// not a write.
async fn insert_pairs(
    tx: &mut Transaction<'_>,
    pg: bool,
    template: &'static str,
    rows: &BTreeSet<(i64, i64, &str)>,
) -> laravel::Result<()> {
    for (issue_id, project_id, value) in rows {
        q(tx, pg, template)
            .bind(*project_id)
            .bind(*issue_id)
            .bind(*value)
            .statement()
            .await?;
    }
    Ok(())
}

fn issue_state(row: &Row) -> laravel::Result<IssueState> {
    Ok(IssueState {
        id: row.try_get(0)?,
        status: row.try_get(1)?,
        resolved_in_release: row.try_get(2)?,
        resolved_in_next_release: row.try_get(3)?,
    })
}

/// The query that finds an issue by its fingerprint. It reads the unique index of
/// `(project_id, fingerprint)`.
pub const ISSUE_BY_FINGERPRINT: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release \
     FROM issues WHERE project_id = ? AND fingerprint = ?";

/// The query that finds an issue by its secondary hash. It reads the index of
/// `(project_id, secondary_hash)`.
pub const ISSUE_BY_SECONDARY_HASH: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release \
     FROM issues WHERE project_id = ? AND secondary_hash = ? ORDER BY id LIMIT 1";

/// The issue of the event. The worker tries these lookups in this order, and stops at the first
/// issue (`docs/ingest-v1.md`, section 14):
///
/// 1. The fingerprint.
/// 2. The fingerprint of v0.3.3, for a PHP 8.4 closure name.
/// 3. The bridge fingerprint, for the move from rollbar-php to a Mothtrap SDK.
/// 4. The secondary hash, then the bridge secondary hash.
///
/// Steps 2 and 3 run only when step 1 found no issue, so the unique key of
/// `(project_id, fingerprint)` holds when they write the fingerprint of the event on the issue.
async fn find_issue(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<IssueState>> {
    let mut row = issue_by_fingerprint(tx, pg, event.project_id, &event.fingerprint).await?;
    if let Some(legacy) = &event.legacy {
        match &row {
            None => row = adopt_legacy_issue(tx, pg, event, legacy).await?,
            Some(found) if legacy.secondary_hash != event.secondary_hash => {
                update_legacy_secondary_hash(tx, pg, found.try_get(0)?, event, legacy).await?;
            }
            Some(_) => {}
        }
    }
    if row.is_none()
        && let Some(bridge) = &event.bridge
    {
        row = bridge_issue(tx, pg, event, bridge).await?;
    }
    let secondaries = [
        event.secondary_hash.as_deref(),
        event
            .bridge
            .as_ref()
            .and_then(|bridge| bridge.secondary_hash.as_deref()),
    ];
    for secondary in secondaries.into_iter().flatten() {
        if row.is_some() {
            break;
        }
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

/// Finds the issue of the other SDK by the bridge fingerprint. When the event came from a
/// Mothtrap SDK, the issue of rollbar-php gets the fingerprint and the secondary hash of the
/// event, so the next Mothtrap event finds it in step 1. An issue that a rollbar-php event finds
/// keeps its fingerprint. The caller found no issue with the fingerprint of the event, so the
/// unique key of `(project_id, fingerprint)` holds. The batch holds the write lock, so no other
/// writer sees the issue between the read and the update.
async fn bridge_issue(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    bridge: &Bridge,
) -> laravel::Result<Option<Row>> {
    if bridge.fingerprint == event.fingerprint {
        return Ok(None);
    }
    let Some(row) = issue_by_fingerprint(tx, pg, event.project_id, &bridge.fingerprint).await? else {
        return Ok(None);
    };
    if bridge.form == BridgeForm::RollbarPhp {
        let issue_id: i64 = row.try_get(0)?;
        q(
            tx,
            pg,
            "UPDATE issues SET fingerprint = ?, secondary_hash = COALESCE(?, secondary_hash) WHERE id = ?",
        )
        .bind(event.fingerprint.as_str())
        .bind(event.secondary_hash.as_deref())
        .bind(issue_id)
        .update()
        .await?;
    }
    Ok(Some(row))
}

/// Finds the issue that v0.3.3 stored with the old fingerprint of a PHP 8.4 closure name, and
/// gives it the new fingerprint. The caller found no issue with the new fingerprint, so the
/// unique key of `(project_id, fingerprint)` holds. The secondary hash changes only when it is
/// the old one of the same frames. The batch holds the write lock, so no other writer sees the
/// issue between the read and the update.
async fn adopt_legacy_issue(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    legacy: &Legacy,
) -> laravel::Result<Option<Row>> {
    let Some(row) = issue_by_fingerprint(tx, pg, event.project_id, &legacy.fingerprint).await? else {
        return Ok(None);
    };
    let issue_id: i64 = row.try_get(0)?;
    q(
        tx,
        pg,
        "UPDATE issues SET fingerprint = ?, \
         secondary_hash = CASE WHEN secondary_hash = ? THEN ? ELSE secondary_hash END \
         WHERE id = ?",
    )
    .bind(event.fingerprint.as_str())
    .bind(legacy.secondary_hash.as_deref())
    .bind(event.secondary_hash.as_deref())
    .bind(issue_id)
    .update()
    .await?;
    Ok(Some(row))
}

/// The fingerprint found the issue, but only the secondary hash of v0.3.3 is the old one: a PHP
/// 8.4 closure name is in a frame that is not in-app. The secondary hash changes only when it is
/// the old one of the same frames, as in `adopt_legacy_issue`.
async fn update_legacy_secondary_hash(
    tx: &mut Transaction<'_>,
    pg: bool,
    issue_id: i64,
    event: &NewEvent,
    legacy: &Legacy,
) -> laravel::Result<()> {
    q(
        tx,
        pg,
        "UPDATE issues SET \
         secondary_hash = CASE WHEN secondary_hash = ? THEN ? ELSE secondary_hash END \
         WHERE id = ?",
    )
    .bind(legacy.secondary_hash.as_deref())
    .bind(event.secondary_hash.as_deref())
    .bind(issue_id)
    .update()
    .await?;
    Ok(())
}

/// Adds the issue of the event. Returns None when the project already has an issue with the
/// fingerprint: on Postgres, another writer can add it after the read of this batch.
async fn insert_issue(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent, now: &str) -> laravel::Result<Option<i64>> {
    let row = q(
        tx,
        pg,
        "INSERT INTO issues (project_id, fingerprint, secondary_hash, grouping_version, title, \
         culprit, level, platform, status, is_regression, first_seen, last_seen, times_seen, \
         users_seen, first_release, last_release, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'unresolved', ?, ?ts, ?ts, 1, ?, ?, ?, ?ts, ?ts) \
         ON CONFLICT (project_id, fingerprint) DO NOTHING RETURNING id",
    )
    .bind(event.project_id)
    .bind(event.fingerprint.as_str())
    .bind(event.secondary_hash.as_deref())
    .bind(event.grouping_version)
    .bind(event.title.as_str())
    .bind(event.culprit.as_deref())
    .bind(event.level.as_str())
    .bind(event.platform.as_deref())
    .bind(false)
    .bind(event.received_at.as_str())
    .bind(event.received_at.as_str())
    .bind(i64::from(event.user_id.is_some()))
    .bind(event.release.as_deref())
    .bind(event.release.as_deref())
    .bind(now)
    .bind(now)
    .insert_returning()
    .await?;
    row.map(|row| row.try_get(0)).transpose()
}

/// Counts the event on the issue. When `regression` is true and the issue is still `resolved`,
/// it also opens the issue again. The status guard keeps a status that a user set after the
/// issue read. Returns true when the issue regressed.
async fn update_issue(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    issue_id: i64,
    new_user: bool,
    regression: bool,
    now: &str,
) -> laravel::Result<bool> {
    if regression {
        let regressed = q(
            tx,
            pg,
            "UPDATE issues SET \
             last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
             times_seen = times_seen + 1, users_seen = users_seen + ?, \
             last_release = COALESCE(?, last_release), updated_at = ?ts, \
             status = 'unresolved', resolved_at = NULL, is_regression = ?, regressed_at = ?ts \
             WHERE id = ? AND status = 'resolved'",
        )
        .bind(event.received_at.as_str())
        .bind(event.received_at.as_str())
        .bind(i64::from(new_user))
        .bind(event.release.as_deref())
        .bind(now)
        .bind(true)
        .bind(now)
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
         times_seen = times_seen + 1, users_seen = users_seen + ?, \
         last_release = COALESCE(?, last_release), updated_at = ?ts \
         WHERE id = ?",
    )
    .bind(event.received_at.as_str())
    .bind(event.received_at.as_str())
    .bind(i64::from(new_user))
    .bind(event.release.as_deref())
    .bind(now)
    .bind(issue_id)
    .update()
    .await?;
    Ok(false)
}

/// Counts one event on an issue in its own transaction, with the regression rule already
/// decided. Returns true when the issue regressed. The tests use it to show the status guard of
/// the regression UPDATE: a status that a user set after the read stays.
pub async fn count_on_issue(event: &NewEvent, issue_id: i64, regression: bool, now: &str) -> laravel::Result<bool> {
    let (connection, pg) = connection()?;
    connection
        .transaction(async |tx| update_issue(tx, pg, event, issue_id, false, regression, now).await)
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

/// The `regressed` row of the activity of the issue, with no user: the ingest opened the issue
/// again. The data names the event and its release.
async fn insert_regression_activity(
    tx: &mut Transaction<'_>,
    pg: bool,
    issue_id: i64,
    event: &NewEvent,
    now: &str,
) -> laravel::Result<()> {
    let data = serde_json::json!({ "event_id": event.event_id, "release": event.release }).to_string();
    q(
        tx,
        pg,
        "INSERT INTO issue_activity (issue_id, user_id, type, data, created_at) VALUES (?, NULL, ?, ?json, ?ts)",
    )
    .bind(issue_id)
    .bind("regressed")
    .bind(data)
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
mod tests {
    use super::*;

    fn event(environment: Option<&str>, release: Option<&str>) -> NewEvent {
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
            user_id: None,
            payload: Vec::new(),
            payload_size: 0,
            tags: Vec::new(),
            fingerprint: String::new(),
            secondary_hash: None,
            legacy: None,
            bridge: None,
            grouping_version: 1,
            title: String::new(),
            culprit: None,
        }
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
