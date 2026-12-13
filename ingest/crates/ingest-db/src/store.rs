//! The reads and writes of the ingest. `docs/schema.md` gives each column
//! and its writer.
//!
//! The code of each query is written one time, in the `backend!` macro. The
//! macro makes one module for SQLite and one for Postgres, and
//! `crate::sql` converts the placeholders for each dialect.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{DateTime, Duration, Utc};

use crate::Db;
use crate::error::WriteError;

/// The format of a time column (`docs/schema.md`, "Value formats").
pub fn db_time(time: &DateTime<Utc>) -> String {
    time.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// One row of `project_keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub id: i64,
    pub project_id: i64,
    /// `sentry` or `rollbar`.
    pub kind: String,
    pub public_key: String,
    /// `post_server_item` or `post_client_item` for a Rollbar token.
    pub scope: Option<String>,
    pub is_active: bool,
    pub rate_limit_per_minute: Option<i64>,
}

/// The columns of `projects` that the ingest reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRow {
    pub id: i64,
    pub grouping_version: i64,
    pub scrub_defaults: bool,
    /// The JSON text of `projects.scrub_rules`.
    pub scrub_rules: Option<String>,
    pub rate_limit_per_minute: Option<i64>,
}

/// An active `alert_rules` row with `trigger = 'threshold'`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThresholdRule {
    pub id: i64,
    pub project_id: i64,
    pub count: i64,
    pub window_minutes: i64,
    pub environment: Option<String>,
}

/// The row count and the last `updated_at` of the cached tables. When the
/// stamp changes, the ingest loads the tables again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp(pub Vec<(i64, Option<String>)>);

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
    pub grouping_version: i64,
    pub title: String,
    pub culprit: Option<String>,
}

/// What one batch wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchResult {
    pub inserted: usize,
    /// The events that the database already had (the same project and
    /// event id). The worker drops them.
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
}

/// The issues of a batch: (project id, issue id) and the id of the last
/// event. The threshold rules read them.
type Touched = BTreeMap<(i64, i64), String>;

/// The distinct (issue, value) pairs of a batch for `issue_environments` and
/// `issue_releases`. Each pair is one `INSERT ... ON CONFLICT DO NOTHING`, so
/// a batch writes one statement for each distinct pair, not one for each
/// event. A row is `(issue_id, project_id, value)`. The values come from
/// `NewEvent`, so they have the cut of the `events` columns.
#[derive(Default)]
struct Pairs<'a> {
    environments: BTreeSet<(i64, i64, &'a str)>,
    releases: BTreeSet<(i64, i64, &'a str)>,
}

impl<'a> Pairs<'a> {
    /// Adds the pairs of one event. A null value adds no pair.
    fn add(&mut self, project_id: i64, issue_id: i64, event: &'a NewEvent) {
        if let Some(environment) = event.environment.as_deref() {
            self.environments
                .insert((issue_id, project_id, environment));
        }
        if let Some(release) = event.release.as_deref() {
            self.releases.insert((issue_id, project_id, release));
        }
    }
}

/// The decision of the regression rule (`docs/schema.md`, `issues`).
///
/// - `resolved_in_release` is null: a regression.
/// - It is set and the event has a release that is not equal: a regression,
///   except when the release of the event is older. A release is older when
///   its `releases.id` is lower. An event with no release is not a
///   regression.
fn is_regression(
    resolved_in_release: Option<&str>,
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
        return false;
    }
    match release_ids {
        Some((Some(event_id), Some(resolved_id))) => event_id > resolved_id,
        _ => true,
    }
}

macro_rules! backend {
    ($module:ident, $db:ty, $conn:ty, $pg:expr) => {
        pub(crate) mod $module {
            use super::*;
            use sqlx::Row;

            type Pool = sqlx::Pool<$db>;
            // The concrete type. A projection such as
            // `<DB as Database>::Connection` makes the futures not `Send`
            // (rust-lang/rust#102211).
            type Conn = $conn;

            fn q(template: &'static str) -> &'static str {
                crate::sql::query(template, $pg)
            }

            const BEGIN: &str = if $pg { "BEGIN" } else { "BEGIN IMMEDIATE" };

            pub async fn load_stamp(pool: &Pool) -> Result<Stamp, sqlx::Error> {
                let mut stamp = Vec::new();
                for template in [
                    "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM project_keys",
                    "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM projects",
                    "SELECT COUNT(*), CAST(MAX(updated_at) AS TEXT) FROM alert_rules",
                ] {
                    let row = sqlx::query(q(template)).fetch_one(pool).await?;
                    stamp.push((row.try_get(0)?, row.try_get(1)?));
                }
                Ok(Stamp(stamp))
            }

            pub async fn load_keys(pool: &Pool) -> Result<Vec<KeyRow>, sqlx::Error> {
                let rows = sqlx::query(q(
                    "SELECT id, project_id, kind, public_key, scope, \
                     CAST(is_active AS INTEGER), CAST(rate_limit_per_minute AS BIGINT) \
                     FROM project_keys",
                ))
                .fetch_all(pool)
                .await?;
                rows.iter()
                    .map(|row| {
                        Ok(KeyRow {
                            id: row.try_get(0)?,
                            project_id: row.try_get(1)?,
                            kind: row.try_get(2)?,
                            public_key: row.try_get(3)?,
                            scope: row.try_get(4)?,
                            is_active: row.try_get::<i32, _>(5)? != 0,
                            rate_limit_per_minute: row.try_get(6)?,
                        })
                    })
                    .collect()
            }

            pub async fn load_projects(pool: &Pool) -> Result<Vec<ProjectRow>, sqlx::Error> {
                let rows = sqlx::query(q(
                    "SELECT id, CAST(grouping_version AS BIGINT), CAST(scrub_defaults AS INTEGER), \
                     CAST(scrub_rules AS TEXT), CAST(rate_limit_per_minute AS BIGINT) FROM projects",
                ))
                .fetch_all(pool)
                .await?;
                rows.iter()
                    .map(|row| {
                        Ok(ProjectRow {
                            id: row.try_get(0)?,
                            grouping_version: row.try_get(1)?,
                            scrub_defaults: row.try_get::<i32, _>(2)? != 0,
                            scrub_rules: row.try_get(3)?,
                            rate_limit_per_minute: row.try_get(4)?,
                        })
                    })
                    .collect()
            }

            pub async fn load_threshold_rules(
                pool: &Pool,
            ) -> Result<Vec<ThresholdRule>, sqlx::Error> {
                let rows = sqlx::query(q(
                    "SELECT id, project_id, CAST(threshold_count AS BIGINT), \
                     CAST(threshold_window_minutes AS BIGINT), environment FROM alert_rules \
                     WHERE \"trigger\" = 'threshold' AND CAST(is_active AS INTEGER) = 1 \
                     AND threshold_count IS NOT NULL AND threshold_window_minutes IS NOT NULL",
                ))
                .fetch_all(pool)
                .await?;
                rows.iter()
                    .map(|row| {
                        Ok(ThresholdRule {
                            id: row.try_get(0)?,
                            project_id: row.try_get(1)?,
                            count: row.try_get(2)?,
                            window_minutes: row.try_get(3)?,
                            environment: row.try_get(4)?,
                        })
                    })
                    .collect()
            }

            pub async fn touch_keys(pool: &Pool, ids: &[i64], now: &str) -> Result<(), sqlx::Error> {
                for id in ids {
                    sqlx::query(q("UPDATE project_keys SET last_used_at = ?ts WHERE id = ?"))
                        .bind(now)
                        .bind(id)
                        .execute(pool)
                        .await?;
                }
                Ok(())
            }

            pub async fn write_batch(
                pool: &Pool,
                events: &[NewEvent],
                rules: &[ThresholdRule],
                now: &DateTime<Utc>,
            ) -> Result<BatchResult, sqlx::Error> {
                let mut conn = pool.acquire().await?;
                sqlx::Executor::execute(&mut *conn, BEGIN).await?;
                match write_in_transaction(&mut conn, events, rules, now).await {
                    Ok(result) => match sqlx::Executor::execute(&mut *conn, "COMMIT").await {
                        Ok(_) => Ok(result),
                        Err(error) => {
                            rollback(conn).await;
                            Err(error)
                        }
                    },
                    Err(error) => {
                        rollback(conn).await;
                        Err(error)
                    }
                }
            }

            async fn rollback(mut conn: sqlx::pool::PoolConnection<$db>) {
                if sqlx::Executor::execute(&mut *conn, "ROLLBACK").await.is_err() {
                    // The connection is in an unknown state. Do not give it
                    // back to the pool.
                    conn.close_on_drop();
                }
            }

            async fn write_in_transaction(
                conn: &mut Conn,
                events: &[NewEvent],
                rules: &[ThresholdRule],
                now: &DateTime<Utc>,
            ) -> Result<BatchResult, sqlx::Error> {
                let now_text = db_time(now);
                let mut result = BatchResult::default();
                let mut touched = Touched::new();
                let mut hourly: BTreeMap<(i64, i64, String), i64> = BTreeMap::new();
                let mut pairs = Pairs::default();

                // The releases and the environments first, so the regression
                // rule can compare the release ids.
                let mut releases = HashSet::new();
                let mut environments = HashSet::new();
                for event in events {
                    if let Some(release) = &event.release
                        && releases.insert((event.project_id, release.as_str()))
                    {
                        sqlx::query(q(
                            "INSERT INTO releases (project_id, version, created_at, updated_at) \
                             VALUES (?, ?, ?ts, ?ts) ON CONFLICT (project_id, version) DO NOTHING",
                        ))
                        .bind(event.project_id)
                        .bind(release)
                        .bind(&now_text)
                        .bind(&now_text)
                        .execute(&mut *conn)
                        .await?;
                    }
                    if let Some(environment) = &event.environment
                        && environments.insert((event.project_id, environment.as_str()))
                    {
                        sqlx::query(q(
                            "INSERT INTO environments (project_id, name, is_hidden, created_at, updated_at) \
                             VALUES (?, ?, ?, ?ts, ?ts) ON CONFLICT (project_id, name) DO NOTHING",
                        ))
                        .bind(event.project_id)
                        .bind(environment)
                        .bind(false)
                        .bind(&now_text)
                        .bind(&now_text)
                        .execute(&mut *conn)
                        .await?;
                    }
                }

                for event in events {
                    let duplicate = sqlx::query(q(
                        "SELECT 1 FROM events WHERE project_id = ? AND event_id = ?uuid",
                    ))
                    .bind(event.project_id)
                    .bind(&event.event_id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .is_some();
                    if duplicate {
                        result.duplicates += 1;
                        continue;
                    }

                    let issue_id = match find_issue(conn, event).await? {
                        None => {
                            let id = insert_issue(conn, event, &now_text).await?;
                            let signal = Signal::new(event.project_id, id, "new_issue", &event.event_id);
                            insert_signal(conn, signal, &now_text).await?;
                            result.new_issues += 1;
                            id
                        }
                        Some(issue) => {
                            let new_user = match &event.user_id {
                                Some(user_id) => sqlx::query(q(
                                    "SELECT 1 FROM events WHERE project_id = ? AND user_id = ? AND issue_id = ? LIMIT 1",
                                ))
                                .bind(event.project_id)
                                .bind(user_id)
                                .bind(issue.id)
                                .fetch_optional(&mut *conn)
                                .await?
                                .is_none(),
                                None => false,
                            };
                            let regression = issue.status == "resolved"
                                && is_regression(
                                    issue.resolved_in_release.as_deref(),
                                    event.release.as_deref(),
                                    release_ids(conn, event, issue.resolved_in_release.as_deref())
                                        .await?,
                                );
                            let regressed =
                                update_issue(conn, event, issue.id, new_user, regression, &now_text)
                                    .await?;
                            if regressed {
                                let signal = Signal::new(event.project_id, issue.id, "regression", &event.event_id);
                                insert_signal(conn, signal, &now_text).await?;
                                result.regressions += 1;
                            }
                            issue.id
                        }
                    };

                    let event_row = sqlx::query(q(
                        "INSERT INTO events (project_id, issue_id, event_id, received_at, occurred_at, \
                         environment, \"release\", level, platform, user_id, payload, payload_size) \
                         VALUES (?, ?, ?uuid, ?ts, ?ts, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
                    ))
                    .bind(event.project_id)
                    .bind(issue_id)
                    .bind(&event.event_id)
                    .bind(&event.received_at)
                    .bind(&event.occurred_at)
                    .bind(&event.environment)
                    .bind(&event.release)
                    .bind(&event.level)
                    .bind(&event.platform)
                    .bind(&event.user_id)
                    .bind(&event.payload)
                    .bind(event.payload_size)
                    .fetch_one(&mut *conn)
                    .await?;
                    let event_row_id: i64 = event_row.try_get(0)?;

                    for (key, value) in &event.tags {
                        sqlx::query(q(
                            "INSERT INTO event_tags (event_id, project_id, issue_id, \"key\", \"value\") \
                             VALUES (?, ?, ?, ?, ?)",
                        ))
                        .bind(event_row_id)
                        .bind(event.project_id)
                        .bind(issue_id)
                        .bind(key)
                        .bind(value)
                        .execute(&mut *conn)
                        .await?;
                    }

                    *hourly
                        .entry((issue_id, event.project_id, event.received_hour.clone()))
                        .or_default() += 1;
                    touched.insert((event.project_id, issue_id), event.event_id.clone());
                    pairs.add(event.project_id, issue_id, event);
                    result.inserted += 1;
                }

                for ((issue_id, project_id, hour), count) in hourly {
                    sqlx::query(q(
                        "INSERT INTO issue_hourly_counts (issue_id, project_id, hour, count) \
                         VALUES (?, ?, ?ts, ?) ON CONFLICT (issue_id, hour) \
                         DO UPDATE SET count = issue_hourly_counts.count + excluded.count",
                    ))
                    .bind(issue_id)
                    .bind(project_id)
                    .bind(hour)
                    .bind(count)
                    .execute(&mut *conn)
                    .await?;
                }

                insert_pairs(
                    conn,
                    "INSERT INTO issue_environments (project_id, issue_id, environment) \
                     VALUES (?, ?, ?) ON CONFLICT (issue_id, environment) DO NOTHING",
                    &pairs.environments,
                )
                .await?;
                insert_pairs(
                    conn,
                    "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
                     VALUES (?, ?, ?) ON CONFLICT (issue_id, \"release\") DO NOTHING",
                    &pairs.releases,
                )
                .await?;

                if !rules.is_empty() {
                    result.threshold_signals =
                        thresholds(conn, &touched, rules, now, &now_text).await?;
                }

                Ok(result)
            }

            /// Writes each pair one time. A pair that the table has already
            /// is a probe of the primary key, not a write.
            async fn insert_pairs(
                conn: &mut Conn,
                template: &'static str,
                rows: &BTreeSet<(i64, i64, &str)>,
            ) -> Result<(), sqlx::Error> {
                for (issue_id, project_id, value) in rows {
                    sqlx::query(q(template))
                        .bind(project_id)
                        .bind(issue_id)
                        .bind(*value)
                        .execute(&mut *conn)
                        .await?;
                }
                Ok(())
            }

            async fn find_issue(
                conn: &mut Conn,
                event: &NewEvent,
            ) -> Result<Option<IssueState>, sqlx::Error> {
                let row = sqlx::query(q(
                    "SELECT id, status, resolved_in_release FROM issues WHERE project_id = ? AND fingerprint = ?",
                ))
                .bind(event.project_id)
                .bind(&event.fingerprint)
                .fetch_optional(&mut *conn)
                .await?;
                let row = match (row, &event.secondary_hash) {
                    (Some(row), _) => Some(row),
                    (None, Some(secondary)) => {
                        sqlx::query(q(
                            "SELECT id, status, resolved_in_release FROM issues \
                             WHERE project_id = ? AND secondary_hash = ? ORDER BY id LIMIT 1",
                        ))
                        .bind(event.project_id)
                        .bind(secondary)
                        .fetch_optional(&mut *conn)
                        .await?
                    }
                    (None, None) => None,
                };
                row.map(|row| {
                    Ok(IssueState {
                        id: row.try_get(0)?,
                        status: row.try_get(1)?,
                        resolved_in_release: row.try_get(2)?,
                    })
                })
                .transpose()
            }

            async fn insert_issue(
                conn: &mut Conn,
                event: &NewEvent,
                now: &str,
            ) -> Result<i64, sqlx::Error> {
                let row = sqlx::query(q(
                    "INSERT INTO issues (project_id, fingerprint, secondary_hash, grouping_version, title, \
                     culprit, level, platform, status, is_regression, first_seen, last_seen, times_seen, \
                     users_seen, first_release, last_release, created_at, updated_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'unresolved', ?, ?ts, ?ts, 1, ?, ?, ?, ?ts, ?ts) RETURNING id",
                ))
                .bind(event.project_id)
                .bind(&event.fingerprint)
                .bind(&event.secondary_hash)
                .bind(event.grouping_version)
                .bind(&event.title)
                .bind(&event.culprit)
                .bind(&event.level)
                .bind(&event.platform)
                .bind(false)
                .bind(&event.received_at)
                .bind(&event.received_at)
                .bind(i64::from(event.user_id.is_some()))
                .bind(&event.release)
                .bind(&event.release)
                .bind(now)
                .bind(now)
                .fetch_one(&mut *conn)
                .await?;
                row.try_get(0)
            }

            /// Counts the event on the issue. When `regression` is true and the
            /// issue is still `resolved`, it also opens the issue again. The
            /// status guard keeps a status that a user set after the issue
            /// read. Returns true when the issue regressed.
            pub(super) async fn update_issue(
                conn: &mut Conn,
                event: &NewEvent,
                issue_id: i64,
                new_user: bool,
                regression: bool,
                now: &str,
            ) -> Result<bool, sqlx::Error> {
                if regression {
                    let regressed = sqlx::query(q(
                        "UPDATE issues SET \
                         last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
                         times_seen = times_seen + 1, users_seen = users_seen + ?, \
                         last_release = COALESCE(?, last_release), updated_at = ?ts, \
                         status = 'unresolved', resolved_at = NULL, is_regression = ?, regressed_at = ?ts \
                         WHERE id = ? AND status = 'resolved'",
                    ))
                    .bind(&event.received_at)
                    .bind(&event.received_at)
                    .bind(i64::from(new_user))
                    .bind(&event.release)
                    .bind(now)
                    .bind(true)
                    .bind(now)
                    .bind(issue_id)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected();
                    if regressed > 0 {
                        return Ok(true);
                    }
                }
                sqlx::query(q(
                    "UPDATE issues SET \
                     last_seen = CASE WHEN last_seen < ?ts THEN ?ts ELSE last_seen END, \
                     times_seen = times_seen + 1, users_seen = users_seen + ?, \
                     last_release = COALESCE(?, last_release), updated_at = ?ts \
                     WHERE id = ?",
                ))
                    .bind(&event.received_at)
                    .bind(&event.received_at)
                    .bind(i64::from(new_user))
                    .bind(&event.release)
                    .bind(now)
                    .bind(issue_id)
                    .execute(&mut *conn)
                    .await?;
                Ok(false)
            }

            /// The `releases.id` of the event release and of the resolved
            /// release.
            async fn release_ids(
                conn: &mut Conn,
                event: &NewEvent,
                resolved: Option<&str>,
            ) -> Result<Option<(Option<i64>, Option<i64>)>, sqlx::Error> {
                let (Some(release), Some(resolved)) = (&event.release, resolved) else {
                    return Ok(None);
                };
                let mut ids = [None, None];
                for (index, version) in [release.as_str(), resolved].into_iter().enumerate() {
                    ids[index] = sqlx::query(q(
                        "SELECT id FROM releases WHERE project_id = ? AND version = ?",
                    ))
                    .bind(event.project_id)
                    .bind(version)
                    .fetch_optional(&mut *conn)
                    .await?
                    .map(|row| row.try_get::<i64, _>(0))
                    .transpose()?;
                }
                Ok(Some((ids[0], ids[1])))
            }

            async fn insert_signal(
                conn: &mut Conn,
                signal: Signal<'_>,
                now: &str,
            ) -> Result<(), sqlx::Error> {
                sqlx::query(q(
                    "INSERT INTO issue_signals (project_id, issue_id, kind, event_id, alert_rule_id, data, created_at, attempts) \
                     VALUES (?, ?, ?, ?uuid, ?, ?json, ?ts, 0)",
                ))
                .bind(signal.project_id)
                .bind(signal.issue_id)
                .bind(signal.kind)
                .bind(signal.event_id)
                .bind(signal.alert_rule_id)
                .bind(signal.data)
                .bind(now)
                .execute(&mut *conn)
                .await?;
                Ok(())
            }

            /// Writes at most one threshold signal for each rule and each
            /// issue in each window.
            async fn thresholds(
                conn: &mut Conn,
                touched: &Touched,
                rules: &[ThresholdRule],
                now: &DateTime<Utc>,
                now_text: &str,
            ) -> Result<usize, sqlx::Error> {
                let mut written = 0;
                for ((project_id, issue_id), event_id) in touched {
                    // A plain loop: an iterator with a closure that lives
                    // across an await makes the future not `Send`
                    // (rust-lang/rust#102211).
                    for rule in rules {
                        if rule.project_id != *project_id
                            || rule.count <= 0
                            || rule.window_minutes <= 0
                        {
                            continue;
                        }
                        let since = db_time(&(*now - Duration::minutes(rule.window_minutes)));
                        let fired = sqlx::query(q(
                            "SELECT 1 FROM issue_signals WHERE alert_rule_id = ? AND issue_id = ? \
                             AND kind = 'threshold' AND created_at >= ?ts LIMIT 1",
                        ))
                        .bind(rule.id)
                        .bind(issue_id)
                        .bind(&since)
                        .fetch_optional(&mut *conn)
                        .await?
                        .is_some();
                        if fired {
                            continue;
                        }
                        let row = match &rule.environment {
                            Some(environment) => sqlx::query(q(
                                "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? \
                                 AND received_at >= ?ts AND environment = ? LIMIT ?) AS recent",
                            ))
                            .bind(issue_id)
                            .bind(&since)
                            .bind(environment)
                            .bind(rule.count)
                            .fetch_one(&mut *conn)
                            .await?,
                            None => sqlx::query(q(
                                "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? \
                                 AND received_at >= ?ts LIMIT ?) AS recent",
                            ))
                            .bind(issue_id)
                            .bind(&since)
                            .bind(rule.count)
                            .fetch_one(&mut *conn)
                            .await?,
                        };
                        let count: i64 = row.try_get(0)?;
                        if count >= rule.count {
                            let data = serde_json::json!({
                                "count": count,
                                "window_minutes": rule.window_minutes,
                            })
                            .to_string();
                            let signal = Signal {
                                alert_rule_id: Some(rule.id),
                                data: Some(data),
                                ..Signal::new(*project_id, *issue_id, "threshold", event_id)
                            };
                            insert_signal(conn, signal, now_text).await?;
                            written += 1;
                        }
                    }
                }
                Ok(written)
            }
        }
    };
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

backend!(sqlite, sqlx::Sqlite, sqlx::SqliteConnection, false);
backend!(postgres, sqlx::Postgres, sqlx::PgConnection, true);

impl Db {
    pub async fn load_stamp(&self) -> Result<Stamp, sqlx::Error> {
        match self {
            Db::Sqlite(pool) => sqlite::load_stamp(pool).await,
            Db::Postgres(pool) => postgres::load_stamp(pool).await,
        }
    }

    pub async fn load_keys(&self) -> Result<Vec<KeyRow>, sqlx::Error> {
        match self {
            Db::Sqlite(pool) => sqlite::load_keys(pool).await,
            Db::Postgres(pool) => postgres::load_keys(pool).await,
        }
    }

    pub async fn load_projects(&self) -> Result<Vec<ProjectRow>, sqlx::Error> {
        match self {
            Db::Sqlite(pool) => sqlite::load_projects(pool).await,
            Db::Postgres(pool) => postgres::load_projects(pool).await,
        }
    }

    pub async fn load_threshold_rules(&self) -> Result<Vec<ThresholdRule>, sqlx::Error> {
        match self {
            Db::Sqlite(pool) => sqlite::load_threshold_rules(pool).await,
            Db::Postgres(pool) => postgres::load_threshold_rules(pool).await,
        }
    }

    /// Sets `project_keys.last_used_at`. It does not change `updated_at`.
    pub async fn touch_keys(&self, ids: &[i64], now: &DateTime<Utc>) -> Result<(), sqlx::Error> {
        let now = db_time(now);
        match self {
            Db::Sqlite(pool) => sqlite::touch_keys(pool, ids, &now).await,
            Db::Postgres(pool) => postgres::touch_keys(pool, ids, &now).await,
        }
    }

    /// Writes a batch of events in one transaction: the events and their
    /// tags, the issues and their counters, the hourly counts, the new
    /// releases and environments, the issue filter pairs, and the signals. The error has a class
    /// (`WriteError`), so the worker can drop an event that the database
    /// refuses.
    pub async fn write_batch(
        &self,
        events: &[NewEvent],
        rules: &[ThresholdRule],
        now: &DateTime<Utc>,
    ) -> Result<BatchResult, WriteError> {
        match self {
            Db::Sqlite(pool) => sqlite::write_batch(pool, events, rules, now).await,
            Db::Postgres(pool) => postgres::write_batch(pool, events, rules, now).await,
        }
        .map_err(|error| WriteError::classify(self.backend(), error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    fn event(environment: Option<&str>, release: Option<&str>) -> NewEvent {
        NewEvent {
            project_id: 1,
            event_id: String::new(),
            received_at: String::new(),
            received_hour: String::new(),
            occurred_at: None,
            environment: environment.map(str::to_string),
            release: release.map(str::to_string),
            level: "error".to_string(),
            platform: None,
            user_id: None,
            payload: Vec::new(),
            payload_size: 0,
            tags: Vec::new(),
            fingerprint: String::new(),
            secondary_hash: None,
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
        // index % 30 sets index % 2 and index % 3, so each issue has one
        // environment and one release: 30 statements for each table.
        assert_eq!(pairs.environments.len(), 30);
        assert_eq!(pairs.releases.len(), 30);

        // A null value adds no pair.
        let mut pairs = Pairs::default();
        let bare = event(None, None);
        pairs.add(1, 1, &bare);
        assert!(pairs.environments.is_empty());
        assert!(pairs.releases.is_empty());
    }

    const SQLITE_SCHEMA: &str = include_str!("../../../testdata/schema/sqlite.sql");
    const PG_SCHEMA: &str = include_str!("../../../testdata/schema/pgsql.sql");
    const AT: &str = "2026-12-12 10:00:00";

    /// A database with one project and one issue in `status`. The temp dir
    /// keeps the SQLite file.
    async fn sqlite_with_issue(status: &str) -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("database.sqlite");
        std::fs::File::create(&path).expect("create the database file");
        let config = crate::DbConfig::Sqlite {
            path: path.to_string_lossy().into_owned(),
        };
        let db = Db::connect(&config).await.expect("connect to SQLite");
        db.execute(SQLITE_SCHEMA).await.expect("load the schema");
        seed_issue(&db, status).await;
        (dir, db)
    }

    /// The same database on Postgres, in its own schema. None when
    /// TEST_PG_HOST is not set.
    async fn postgres_with_issue(status: &str) -> Option<Db> {
        let host = std::env::var("TEST_PG_HOST").ok()?;
        let env =
            |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
        let schema = format!("ingest_store_{}_{status}", std::process::id());
        let config = |search_path: &str| crate::DbConfig::Postgres {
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
                "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}"
            ))
            .await
            .expect("create the test schema");
        admin.close().await;
        let db = Db::connect(&config(&schema))
            .await
            .expect("connect with the test schema");
        db.execute(PG_SCHEMA).await.expect("load the schema");
        seed_issue(&db, status).await;
        Some(db)
    }

    async fn seed_issue(db: &Db, status: &str) {
        db.execute(&format!(
            "INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (1, 'Example', 'example', '{AT}', '{AT}'); \
             INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (1, 1, 'Shop', 'shop', '{AT}', '{AT}'); \
             INSERT INTO issues (id, project_id, fingerprint, title, level, status, first_seen, last_seen, times_seen, created_at, updated_at) \
             VALUES (1, 1, 'f1', 'Error', 'error', '{status}', '{AT}', '{AT}', 1, '{AT}', '{AT}')"
        ))
        .await
        .expect("seed the issue");
    }

    /// The status, `times_seen` and `is_regression` of issue 1.
    async fn issue_row(db: &Db) -> (String, i64, bool) {
        const SQL: &str = "SELECT status, CAST(times_seen AS BIGINT), CAST(is_regression AS INTEGER) FROM issues WHERE id = 1";
        match db {
            Db::Sqlite(pool) => {
                let row = sqlx::query(SQL)
                    .fetch_one(pool)
                    .await
                    .expect("read the issue");
                (row.get(0), row.get(1), row.get::<i32, _>(2) != 0)
            }
            Db::Postgres(pool) => {
                let row = sqlx::query(SQL)
                    .fetch_one(pool)
                    .await
                    .expect("read the issue");
                (row.get(0), row.get(1), row.get::<i32, _>(2) != 0)
            }
        }
    }

    /// Writes an event to issue 1 as a regression: the worker read the
    /// issue as resolved.
    async fn regress(db: &Db) -> bool {
        let mut event = event(None, None);
        event.received_at = "2026-12-12 11:00:00".to_string();
        match db {
            Db::Sqlite(pool) => {
                let mut conn = pool.acquire().await.expect("a connection");
                sqlite::update_issue(&mut conn, &event, 1, false, true, AT).await
            }
            Db::Postgres(pool) => {
                let mut conn = pool.acquire().await.expect("a connection");
                postgres::update_issue(&mut conn, &event, 1, false, true, AT).await
            }
        }
        .expect("update the issue")
    }

    /// Writes a regression event to issue 1 in `status`, on SQLite and on
    /// Postgres. Returns for each database the driver, the return value of
    /// `update_issue`, and the issue row after it.
    async fn regress_in(status: &str) -> Vec<(&'static str, bool, (String, i64, bool))> {
        let (_dir, sqlite) = sqlite_with_issue(status).await;
        let mut dbs = vec![sqlite];
        dbs.extend(postgres_with_issue(status).await);
        let mut rows = Vec::new();
        for db in &dbs {
            let regressed = regress(db).await;
            rows.push((db.driver(), regressed, issue_row(db).await));
        }
        rows
    }

    /// A user mutes the issue after the worker read it as resolved. The
    /// regression must not overwrite the mute (B-010). The event still
    /// counts.
    #[tokio::test]
    async fn a_regression_does_not_overwrite_a_status_that_a_user_changed() {
        for (driver, regressed, row) in regress_in("muted").await {
            assert!(!regressed, "{driver}");
            assert_eq!(row, ("muted".to_string(), 2, false), "{driver}");
        }
    }

    #[tokio::test]
    async fn a_regression_reopens_a_resolved_issue() {
        for (driver, regressed, row) in regress_in("resolved").await {
            assert!(regressed, "{driver}");
            assert_eq!(row, ("unresolved".to_string(), 2, true), "{driver}");
        }
    }

    #[test]
    fn the_regression_rule() {
        // Resolved with no release: each event is a regression.
        assert!(is_regression(None, None, None));
        assert!(is_regression(None, Some("1.0"), None));
        // Resolved in 1.0: an event of 1.0 or with no release is not.
        assert!(!is_regression(Some("1.0"), Some("1.0"), None));
        assert!(!is_regression(Some("1.0"), None, None));
        // A newer release is a regression. An older release is not.
        assert!(is_regression(
            Some("1.0"),
            Some("1.1"),
            Some((Some(5), Some(3)))
        ));
        assert!(!is_regression(
            Some("1.0"),
            Some("0.9"),
            Some((Some(2), Some(3)))
        ));
        // The resolved release is not in the table: a regression.
        assert!(is_regression(
            Some("1.0"),
            Some("1.1"),
            Some((Some(5), None))
        ));
    }
}
