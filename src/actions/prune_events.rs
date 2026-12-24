//! Deletes the events that are older than the retention of their project, in batches of 5,000.
//! The issues and the hourly counts stay, so the charts and the counters do not change. It also
//! deletes the processed issue signals that are older than 30 days, the counts of the events with no
//! details after the longest window of a threshold rule, and the lost events after 30 days. It starts
//! the purge of a deleted issue again when the purge did not end in one day.
//!
//! On SQLite, the prune ends with a checkpoint that empties the WAL file. The deletes of a large
//! prune fill the WAL file, and without the checkpoint the file kept that size.

use laravel::db::{self, Driver};
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::actions::purge_issue;
use crate::jobs::PurgeIssue;
use crate::models::{Project, ProjectId};
use crate::support::{transaction, utc};

/// The most events of one delete.
pub const BATCH: i64 = 5000;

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

    // A deleted issue normally goes away in some minutes. Its job is gone when an operator clears the
    // queue, or after 3 failures.
    for issue_id in purge_issue::left_behind(days_ago(1)?).await? {
        PurgeIssue { issue_id }.dispatch().await?;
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
    let is_sqlite = db::default_connection().is_ok_and(|connection| connection.driver() == Driver::Sqlite);
    if !is_sqlite {
        return;
    }

    if let Err(error) = db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await {
        tracing::warn!(%error, "The prune cannot empty the SQLite WAL file.");
    }
}

/// Deletes the old events of one project, with their tags, and returns the count.
async fn prune_project(project: &Project) -> laravel::Result<u64> {
    // The times are `YYYY-MM-DD HH:MM:SS` text in UTC on SQLite, so the cutoff binds through
    // `support::utc`.
    let cutoff_second =
        laravel::now().timestamp().as_second() - i64::from(project.event_retention_days) * SECONDS_PER_DAY;
    let cutoff = utc::civil(Timestamp::from_second(cutoff_second)?);
    let project_id = project.id;
    let mut deleted = 0;

    loop {
        let ids: Vec<i64> = db::query!(
            "SELECT id FROM events WHERE project_id = {project_id} AND received_at < {cutoff} ORDER BY id LIMIT {BATCH}"
        )
        .select_as::<i64>()
        .await?;

        if ids.is_empty() {
            break;
        }

        let count = ids.len() as u64;

        transaction::write(async |_| {
            db::query!("DELETE FROM event_tags WHERE event_id IN ({...ids})")
                .delete()
                .await?;
            db::query!("DELETE FROM events WHERE id IN ({...ids})").delete().await?;

            Ok(())
        })
        .await?;

        deleted += count;

        if count < BATCH as u64 {
            break;
        }
    }

    Ok(deleted)
}
