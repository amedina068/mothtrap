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
//! **The close.** The transaction that changes the state moves the row to `alert_incident_closes`. So a
//! change of the state always leaves a record of its close, also when the process stops right after the
//! commit. `actions::close_incidents` sends the waiting closes to PagerDuty.
//!
//! **The order.** A close can go out while an alert is on its way. The alert locks the issue, reads its
//! state and adds the row in one transaction. After the send, the alert looks for its row again. If the
//! row is gone, it adds one more close, which then goes out after the send.

use laravel::db::{self, col, values};

use super::close_incidents;
use crate::models::{IssueId, IssueStatus, ProjectId};
use crate::support::{transaction, utc};

/// The most rows of one insert. SQLite and Postgres limit the values of a statement.
const INSERT_ROWS: usize = 1000;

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

/// Whether the channel has an incident that PagerDuty can still show as open. A waiting close counts,
/// because PagerDuty does not have it yet.
pub async fn any_open(channel_id: i64) -> laravel::Result<bool> {
    for table in ["alert_incidents", "alert_incident_closes"] {
        let found = db::table(table)
            .filter(col("notification_channel_id").eq(channel_id))
            .exists()
            .await?;
        if found {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Closes each open incident of the issues. Call it in the transaction that changes the state of the
/// issues. With no open incident it does one statement for all the issues.
pub async fn close(issues: &[IssueId]) -> laravel::Result<()> {
    if issues.is_empty() {
        return Ok(());
    }

    let closed = db::query!(
        "DELETE FROM alert_incidents WHERE issue_id IN ({...issues}) RETURNING notification_channel_id, dedup_key"
    )
    .delete_returning_all_as::<Incident>()
    .await?;

    wait_for_close(closed).await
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

    wait_for_close(closed).await
}

/// Adds the closes in the transaction of the caller, and starts to send them after the commit.
async fn wait_for_close(incidents: Vec<Incident>) -> laravel::Result<()> {
    if incidents.is_empty() {
        return Ok(());
    }

    let now = utc::now();
    for chunk in incidents.chunks(INSERT_ROWS) {
        let rows: Vec<_> = chunk
            .iter()
            .map(|incident| {
                values! {
                    notification_channel_id: incident.notification_channel_id,
                    dedup_key: incident.dedup_key.as_str(),
                    created_at: now,
                }
            })
            .collect();
        db::table("alert_incident_closes").insert(rows).await?;
    }

    db::after_commit(async || {
        close_incidents::start().await;

        Ok(())
    })
    .await
}

/// Closes the incident with this key, if it is not the open incident of an issue. The check and the
/// insert are one statement, so no state change can come between them. A deleted channel gets no close.
///
/// # Errors
///
/// After an error, nobody knows if the incident is open. A close then can end the incident of an issue
/// that still needs a person, so this function adds nothing. The caller tries the alert again.
pub async fn close_unless_open(channel_id: i64, dedup_key: &str) -> laravel::Result<()> {
    let now = utc::now();
    let added = db::query!(
        "INSERT INTO alert_incident_closes (notification_channel_id, dedup_key, created_at) \
         SELECT id, {dedup_key}, {now} FROM notification_channels WHERE id = {channel_id} AND NOT EXISTS \
         (SELECT 1 FROM alert_incidents WHERE notification_channel_id = {channel_id} AND dedup_key = {dedup_key})"
    )
    .insert()
    .await?;

    if added.rows_affected() > 0 {
        close_incidents::start().await;
    }

    Ok(())
}
