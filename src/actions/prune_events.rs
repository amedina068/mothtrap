//! Deletes the events that are older than the retention of their project, in batches of 1,000.
//! The issues and the hourly counts stay, so the charts and the counters do not change. It also
//! deletes the processed issue signals that are older than 30 days, the counts of the events with no
//! details after the longest window of a threshold rule, and the lost events after 30 days. It starts
//! the purge of the deleted issues again when a purge did not end in one day.
//!
//! On SQLite, the prune ends with a checkpoint that empties the WAL file. The deletes of a large
//! prune fill the WAL file, and without the checkpoint the file kept that size.

use std::time::Duration;

use laravel::db::{self, Driver};
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::actions::purge_issues;
use crate::models::{IssueId, Project, ProjectId};
use crate::support::{transaction, utc};

/// The most events of one delete. SQLite has one writer, so the ingest waits while a delete runs.
/// 5,000 events with their tags used 0.5 to 3.5 seconds of processor time on a fast computer, and
/// the ingest waits at most 5 seconds. 1,000 events used 0.1 to 0.2 seconds.
pub const BATCH: i64 = 1000;

/// The wait between two deletes on SQLite. A writer that waits for the lock tries again after at
/// most 100 ms. With no wait, the next delete can take the lock before that writer.
const SQLITE_PAUSE: Duration = Duration::from_millis(100);

/// Processed signals older than this many days are deleted.
pub const SIGNAL_DAYS: i64 = 30;

/// The rows of `issue_sampled_counts` older than this many days are deleted. The longest window of a
/// threshold rule is 7 days.
pub const SAMPLED_DAYS: i64 = 8;

/// The rows of `project_event_losses` older than this many days are deleted.
pub const LOSS_DAYS: i64 = 30;

/// The seconds of one day. The retention counts days of 24 hours in UTC.
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct PruneResult {
    pub deleted_events: u64,
    pub deleted_signals: u64,
    pub projects: Vec<PrunedProject>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PrunedProject {
    pub id: ProjectId,
    pub name: String,
    pub deleted: u64,
    pub retention_days: i16,
}

pub async fn prune_events() -> laravel::Result<PruneResult> {
    let mut result = PruneResult::default();
    let projects = Project::query().order_by(Project::id.asc()).get().await?;

    for project in projects {
        let deleted = prune_project(&project).await?;

        if deleted > 0 {
            result.deleted_events += deleted;
            result.projects.push(PrunedProject {
                id: project.id,
                name: project.name,
                deleted,
                retention_days: project.event_retention_days,
            });
        }
    }

    let signal_cutoff = days_ago(SIGNAL_DAYS)?;
    result.deleted_signals =
        db::query!("DELETE FROM issue_signals WHERE processed_at IS NOT NULL AND processed_at < {signal_cutoff}")
            .delete()
            .await?;
    let sampled_cutoff = days_ago(SAMPLED_DAYS)?;
    db::query!("DELETE FROM issue_sampled_counts WHERE bucket < {sampled_cutoff}")
        .delete()
        .await?;
    let loss_cutoff = days_ago(LOSS_DAYS)?;
    db::query!("DELETE FROM project_event_losses WHERE hour < {loss_cutoff}")
        .delete()
        .await?;

    // A deleted issue normally goes away in some minutes. The chain of its purge is gone when an
    // operator clears the queue, or after 3 failures.
    if purge_issues::is_left_behind(days_ago(1)?).await? {
        purge_issues::start().await?;
    }

    checkpoint_sqlite_wal().await;

    Ok(result)
}

fn days_ago(days: i64) -> laravel::Result<civil::DateTime> {
    Ok(utc::civil(Timestamp::from_second(
        laravel::now().timestamp().as_second() - days * SECONDS_PER_DAY,
    )?))
}

/// Copies the WAL into the SQLite database and sets the WAL file to zero bytes
/// (`wal_checkpoint(TRUNCATE)`). A reader that holds an old snapshot can stop it. The prune still
/// succeeds, and the size limit of the WAL (`config::database::SQLITE_JOURNAL_SIZE_LIMIT`) applies
/// at the next checkpoint.
pub async fn checkpoint_sqlite_wal() {
    if !is_sqlite() {
        return;
    }

    if let Err(error) = db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await {
        tracing::warn!(%error, "The prune cannot empty the SQLite WAL file.");
    }
}

/// Deletes the old events of one project, with their tags, and returns the count of the events. It
/// also deletes the browsers, the systems and the devices that no event of an issue has now.
async fn prune_project(project: &Project) -> laravel::Result<u64> {
    // The times are `YYYY-MM-DD HH:MM:SS` text in UTC on SQLite, so the cutoff binds through
    // `support::utc`.
    let cutoff_second =
        laravel::now().timestamp().as_second() - i64::from(project.event_retention_days) * SECONDS_PER_DAY;
    let cutoff = utc::civil(Timestamp::from_second(cutoff_second)?);
    let project_id = project.id;
    let mut deleted = 0;

    loop {
        // The order of the (`project_id`, `received_at`) index. An order by id sorted each old event
        // of the project for each batch.
        let ids: Vec<i64> = db::query!(
            "SELECT id FROM events WHERE project_id = {project_id} AND received_at < {cutoff} \
             ORDER BY received_at, id LIMIT {BATCH}"
        )
        .select_as::<i64>()
        .await?;

        if ids.is_empty() {
            break;
        }

        let count = ids.len() as u64;
        delete_events(ids).await?;

        deleted += count;

        if count < BATCH as u64 {
            break;
        }
    }

    // A row has the day of its newest event. When the full day is before the cutoff, no event has the
    // value now.
    let cutoff_day = cutoff.date().to_datetime(civil::Time::midnight());
    delete_clients(project_id, cutoff_day).await?;
    delete_terms(project_id, cutoff_day).await?;

    Ok(deleted)
}

/// Deletes the rows of `issue_clients` with a day before `cutoff_day`, in batches. Each batch starts
/// after the last row of the batch before it, in the order of the (`project_id`, `key`, `value`,
/// `issue_id`) index, so no batch reads the rows that stay again.
async fn delete_clients(project_id: ProjectId, cutoff_day: civil::DateTime) -> laravel::Result<()> {
    let mut last = (String::new(), String::new(), IssueId::from(0));

    loop {
        let (key, value, issue_id) = &last;
        let rows: Vec<(String, String, IssueId)> = db::query!(
            "SELECT key, value, issue_id FROM issue_clients \
             WHERE project_id = {project_id} AND last_seen_day < {cutoff_day} \
             AND (key, value, issue_id) > ({key}, {value}, {issue_id}) \
             ORDER BY key, value, issue_id LIMIT {BATCH}"
        )
        .select_as()
        .await?;
        let Some(end) = rows.last() else {
            return Ok(());
        };
        let is_last = rows.len() < BATCH as usize;

        transaction::write(async |_| {
            for same in rows.chunk_by(|a, b| (&a.0, &a.1) == (&b.0, &b.1)) {
                let (key, value, _) = &same[0];
                let issues: Vec<IssueId> = same.iter().map(|row| row.2).collect();
                // The ingest can write a newer day after the read.
                db::query!(
                    "DELETE FROM issue_clients WHERE issue_id IN ({...issues}) AND key = {key} \
                     AND value = {value} AND last_seen_day < {cutoff_day}"
                )
                .delete()
                .await?;
            }

            Ok(())
        })
        .await?;
        pause().await;

        if is_last {
            return Ok(());
        }
        last = end.clone();
    }
}

/// Deletes the rows of `issue_terms` with a day before `cutoff_day`, in batches, as `delete_clients`
/// does for its table, in the order of the (`project_id`, `kind`, `value`, `issue_id`) index.
async fn delete_terms(project_id: ProjectId, cutoff_day: civil::DateTime) -> laravel::Result<()> {
    let mut last = (String::new(), String::new(), IssueId::from(0));

    loop {
        let (kind, value, issue_id) = &last;
        let rows: Vec<(String, String, IssueId)> = db::query!(
            "SELECT kind, value, issue_id FROM issue_terms \
             WHERE project_id = {project_id} AND last_seen_day < {cutoff_day} \
             AND (kind, value, issue_id) > ({kind}, {value}, {issue_id}) \
             ORDER BY kind, value, issue_id LIMIT {BATCH}"
        )
        .select_as()
        .await?;
        let Some(end) = rows.last() else {
            return Ok(());
        };
        let is_last = rows.len() < BATCH as usize;

        transaction::write(async |_| {
            for same in rows.chunk_by(|a, b| (&a.0, &a.1) == (&b.0, &b.1)) {
                let (kind, value, _) = &same[0];
                let issues: Vec<IssueId> = same.iter().map(|row| row.2).collect();
                // The ingest can write a newer day after the read.
                db::query!(
                    "DELETE FROM issue_terms WHERE issue_id IN ({...issues}) AND kind = {kind} \
                     AND value = {value} AND last_seen_day < {cutoff_day}"
                )
                .delete()
                .await?;
            }

            Ok(())
        })
        .await?;
        pause().await;

        if is_last {
            return Ok(());
        }
        last = end.clone();
    }
}

/// Deletes these events and their tags in one write transaction, then lets other writers in.
pub async fn delete_events(ids: Vec<i64>) -> laravel::Result<()> {
    delete_event_rows(ids).await?;
    pause().await;

    Ok(())
}

/// Deletes these events and their tags in one write transaction.
pub async fn delete_event_rows(ids: Vec<i64>) -> laravel::Result<()> {
    transaction::write(async |_| {
        db::query!("DELETE FROM event_tags WHERE event_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM events WHERE id IN ({...ids})").delete().await?;

        Ok(())
    })
    .await
}

/// Waits as long as the last write took. On SQLite it waits at least `SQLITE_PAUSE`, so a writer that
/// waits always gets the lock.
pub async fn pause_after(write: Duration) {
    let pause = if is_sqlite() { write.max(SQLITE_PAUSE) } else { write };
    tokio::time::sleep(pause).await;
}

/// On SQLite, lets a writer that waits take the lock.
async fn pause() {
    if is_sqlite() {
        tokio::time::sleep(SQLITE_PAUSE).await;
    }
}

fn is_sqlite() -> bool {
    db::default_connection().is_ok_and(|connection| connection.driver() == Driver::Sqlite)
}
