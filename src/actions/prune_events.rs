//! Deletes the events that are older than the retention of their project, in batches of 5,000.
//! The issues and the hourly counts stay, so the charts and the counters do not change. It also
//! deletes the processed issue signals that are older than 30 days.

use laravel::db;
use laravel::time::{Timestamp, civil, tz};
use serde::Serialize;

use crate::models::Project;

/// The most events of one delete.
pub const BATCH: i64 = 5000;

/// Processed signals older than this many days are deleted.
pub const SIGNAL_DAYS: i64 = 30;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct PruneResult {
    pub deleted_events: u64,
    pub deleted_signals: u64,
    pub projects: Vec<PrunedProject>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PrunedProject {
    pub id: i64,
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

    // The app writes processed_at, so the cutoff binds in the time format of the app.
    let signal_cutoff = laravel::now().timestamp().as_second() - SIGNAL_DAYS * 86_400;
    let signal_cutoff = Timestamp::from_second(signal_cutoff)?;
    result.deleted_signals =
        db::query!("DELETE FROM issue_signals WHERE processed_at IS NOT NULL AND processed_at < {signal_cutoff}")
            .delete()
            .await?;

    Ok(result)
}

/// Deletes the old events of one project, with their tags, and returns the count.
async fn prune_project(project: &Project) -> laravel::Result<u64> {
    // The ingest writes received_at as `YYYY-MM-DD HH:MM:SS` text in UTC, so the cutoff binds as a
    // civil date-time in UTC.
    let cutoff_second = laravel::now().timestamp().as_second() - i64::from(project.event_retention_days) * 86_400;
    let cutoff: civil::DateTime = tz::Offset::UTC.to_datetime(Timestamp::from_second(cutoff_second)?);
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

        db::transaction(async |_| {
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
