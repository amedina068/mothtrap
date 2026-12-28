//! The open incidents of the PagerDuty channels, in the table `alert_incidents`.
//!
//! An issue has at most one open incident in each channel. The send of an alert opens it, and each
//! later alert of the issue goes to the same incident. A resolve, a mute or a delete of the issue
//! closes it.
//!
//! **The key.** Each incident gets a new random `dedup_key`. So two Mothtrap servers with one
//! integration key do not mix their incidents. A late close of an old incident also cannot close the
//! next incident of the same issue.
//!
//! **The order.** The worker can run many jobs at one time, so a close can run while an alert is on its
//! way. The alert locks the issue, reads its state and adds the row in one transaction. The close
//! removes the row in the transaction that changes the state. After the send, the alert looks for its
//! row again. If the row is gone, it queues one more close, which then runs after the send.

use laravel::db::{self, col, values};
use laravel::queue;

use crate::jobs::ResolveIncident;
use crate::models::{IssueId, IssueStatus, ProjectId};
use crate::support::{transaction, utc};

/// An open incident of a channel.
#[derive(Debug, Clone, db::FromRow)]
struct Incident {
    notification_channel_id: i64,
    dedup_key: String,
}

/// The key of the open incident of the issue in the channel. It adds the incident when there is none.
/// The answer is `None` when no person needs an incident now, because the issue is resolved, muted or
/// deleted, or because its project is deleted.
pub async fn open(channel_id: i64, issue_id: IssueId) -> laravel::Result<Option<String>> {
    transaction::write(async |_| {
        // On Postgres, a change of the state waits for these locks, and then finds the row.
        let project = db::table("issues")
            .filter(col("id").eq(issue_id) & col("deleted_at").is_null())
            .filter(col("status").eq(IssueStatus::Unresolved.as_str()))
            .shared_lock()
            .value::<ProjectId>("project_id")
            .await?;
        let Some(project_id) = project else {
            return Ok(None);
        };
        let live = db::table("projects")
            .filter(col("id").eq(project_id) & col("deleted_at").is_null())
            .shared_lock()
            .value::<ProjectId>("id")
            .await?;
        if live.is_none() {
            return Ok(None);
        }

        db::table("alert_incidents")
            .insert_or_ignore(values! {
                notification_channel_id: channel_id,
                issue_id: issue_id,
                dedup_key: format!("mothtrap-{}", laravel::str::uuid()),
                opened_at: utc::now(),
            })
            .await?;

        db::table("alert_incidents")
            .filter(col("notification_channel_id").eq(channel_id) & col("issue_id").eq(issue_id))
            .value::<String>("dedup_key")
            .await
    })
    .await
}

/// Whether the incident with this key is still open.
pub async fn is_open(channel_id: i64, issue_id: IssueId, dedup_key: &str) -> laravel::Result<bool> {
    db::table("alert_incidents")
        .filter(col("notification_channel_id").eq(channel_id) & col("issue_id").eq(issue_id))
        .filter(col("dedup_key").eq(dedup_key))
        .exists()
        .await
}

/// Whether the channel has an open incident.
pub async fn any_open(channel_id: i64) -> laravel::Result<bool> {
    db::table("alert_incidents")
        .filter(col("notification_channel_id").eq(channel_id))
        .exists()
        .await
}

/// Closes each open incident of the issues. Call it in the transaction that changes the state of the
/// issues. It does one statement for all the issues, and the queue gets the jobs after the commit.
pub async fn close(issues: &[IssueId]) -> laravel::Result<()> {
    if issues.is_empty() {
        return Ok(());
    }

    let closed = db::query!(
        "DELETE FROM alert_incidents WHERE issue_id IN ({...issues}) RETURNING notification_channel_id, dedup_key"
    )
    .delete_returning_all_as::<Incident>()
    .await?;

    queue_closes(closed).await
}

/// Closes each open incident of the issues of the project. Call it in the transaction that hides the
/// project. The statement starts at the incidents, because a project can have many issues.
pub async fn close_project(project_id: ProjectId) -> laravel::Result<()> {
    let closed = db::query!(
        "DELETE FROM alert_incidents WHERE EXISTS \
         (SELECT 1 FROM issues WHERE issues.id = alert_incidents.issue_id AND issues.project_id = {project_id}) \
         RETURNING notification_channel_id, dedup_key"
    )
    .delete_returning_all_as::<Incident>()
    .await?;

    queue_closes(closed).await
}

async fn queue_closes(incidents: Vec<Incident>) -> laravel::Result<()> {
    if incidents.is_empty() {
        return Ok(());
    }

    queue::bulk(incidents.into_iter().map(|incident| ResolveIncident {
        channel_id: incident.notification_channel_id,
        dedup_key: incident.dedup_key,
    }))
    .await?;

    Ok(())
}
