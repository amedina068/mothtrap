//! Deletes a project with its keys, issues, events and alert rules.
//!
//! A project can hold millions of events, so the request does not delete them. The request sets
//! `deleted_at` and deletes the keys: the dashboard hides the project at once, and the ingest
//! refuses its events within 5 seconds. The `PurgeProject` job then deletes the rows in batches,
//! and deletes the project row last. The foreign keys cascade the few rows that are left: the
//! releases, the environments and the alert rules.
//!
//! No person can resolve an issue of a deleted project, so the request also closes its open PagerDuty
//! incidents.

use std::time::Instant;

use laravel::db;

use crate::actions::purge_issues::TERM_STEP;
use crate::actions::{alert_incidents, prune_events};
use crate::jobs::PurgeProject;
use crate::models::{Project, ProjectId, ProjectKey};
use crate::support::{transaction, utc};

#[derive(db::FromRow)]
struct IssueRow {
    id: i64,
}

/// The result of one run of `purge_rows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The project and all its rows are gone.
    Done,
    /// The run used its budget. Run it again.
    More,
}

/// Hides the project, deletes its keys and queues the job that deletes the rest. The job waits
/// for the commit.
pub async fn start_delete(project: &Project) -> laravel::Result<()> {
    let project_id = project.id;

    transaction::write(async move |_| {
        let now = utc::now();

        db::query!("UPDATE projects SET deleted_at = {now}, updated_at = {now} WHERE id = {project_id}")
            .update()
            .await?;

        ProjectKey::query()
            .filter(ProjectKey::project_id.eq(project_id))
            .delete()
            .await?;

        alert_incidents::close_project(project_id).await?;
        PurgeProject { project_id }.dispatch().await?;

        Ok(())
    })
    .await
}

/// Deletes at most `max_batches` batches. A batch has at most `batch_size` events with their tags,
/// or `batch_size / 50` issues. Each batch commits on its own, so no batch holds a lock for long.
pub async fn purge_rows(project_id: ProjectId, batch_size: i64, max_batches: usize) -> laravel::Result<Progress> {
    let mut batches = 0;

    while batches < max_batches {
        batches += 1;

        if delete_events(project_id, batch_size).await? == 0 {
            break;
        }
    }

    // The issues go in small groups. Their hourly counts, filter pairs and signals go first.
    let issues_per_batch = (batch_size / 50).max(1);

    while batches < max_batches {
        batches += 1;

        let ids: Vec<i64> =
            db::query!("SELECT id FROM issues WHERE project_id = {project_id} ORDER BY id LIMIT {issues_per_batch}")
                .select_as::<IssueRow>()
                .await?
                .into_iter()
                .map(|row| row.id)
                .collect();

        if ids.is_empty() {
            db::query!("DELETE FROM projects WHERE id = {project_id}")
                .delete()
                .await?;

            return Ok(Progress::Done);
        }

        // The search rows go first, in steps: an issue can have one for each user.
        let step = Instant::now();
        let terms = db::query!(
            "DELETE FROM issue_terms WHERE (issue_id, kind, value) IN \
             (SELECT issue_id, kind, value FROM issue_terms WHERE issue_id IN ({...ids}) LIMIT {TERM_STEP})"
        )
        .delete()
        .await?;
        if terms == u64::from(TERM_STEP) {
            prune_events::pause_after(step.elapsed()).await;
            continue;
        }

        db::query!("DELETE FROM issue_hourly_counts WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issue_sampled_counts WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issue_environments WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issue_releases WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issue_clients WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issue_signals WHERE issue_id IN ({...ids})")
            .delete()
            .await?;
        db::query!("DELETE FROM issues WHERE id IN ({...ids})").delete().await?;
    }

    Ok(Progress::More)
}

/// Deletes one batch of events with their tags and returns its size. The tags go by `event_id`, so
/// the delete needs no index of `event_tags` on `project_id`.
async fn delete_events(project_id: ProjectId, batch_size: i64) -> laravel::Result<usize> {
    let ids: Vec<i64> =
        db::query!("SELECT id FROM events WHERE project_id = {project_id} ORDER BY received_at, id LIMIT {batch_size}")
            .select_as::<i64>()
            .await?;
    let count = ids.len();

    if count > 0 {
        prune_events::delete_events(ids).await?;
    }

    Ok(count)
}
