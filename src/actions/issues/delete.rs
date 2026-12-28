//! Deletes issues, and can also discard their groups.
//!
//! An issue can have millions of events, so the request does not delete them. The request sets
//! `deleted_at` and the status `deleted`: each page, the API and the search hide the issue at once. It
//! also takes the two hashes from the issue, so the next event of the group makes a new issue. The
//! `PurgeIssues` job then deletes the rows in small steps.
//!
//! With "discard", the hashes go to `discarded_groups`. The ingest reads that table before it makes an
//! issue, and it only counts the event.

use laravel::db::{self, Values, col, values};
use laravel::time::civil;

use crate::actions::{alert_incidents, purge_issues};
use crate::models::{Issue, IssueId, Level, Project, ProjectId, User};
use crate::services::project_access;
use crate::support::{transaction, utc};

use super::change_state;

/// The part of an issue that `discarded_groups` keeps.
#[derive(Debug, Clone, db::FromRow)]
struct Group {
    id: IssueId,
    fingerprint: String,
    secondary_hash: Option<String>,
    grouping_version: i16,
    title: String,
    culprit: Option<String>,
    level: Level,
    platform: Option<String>,
}

const GROUP_COLUMNS: [&str; 8] = [
    "id",
    "fingerprint",
    "secondary_hash",
    "grouping_version",
    "title",
    "culprit",
    "level",
    "platform",
];

/// Deletes the issues of the project, and returns how many it found. Ids of another project and of
/// deleted issues are ignored. The actor must be an admin or an owner, as for the delete of the
/// project. Else 403.
pub async fn delete(project: &Project, ids: &[IssueId], actor: &User, discard: bool) -> laravel::Result<usize> {
    let role = project_access::role_in(actor.id, project).await?;
    if role.is_none_or(|role| role < project_access::MANAGE) {
        laravel::abort!(403);
    }

    let project_id = project.id;
    let deleted = transaction::write(async |_| {
        let now = utc::now();
        let groups: Vec<Group> = db::table("issues")
            .select(GROUP_COLUMNS)
            .filter(col("project_id").eq(project_id) & col("deleted_at").is_null())
            .filter(col("id").is_in(ids))
            .order_by(col("id").asc())
            .lock_for_update()
            .get()
            .await?;

        for group in &groups {
            if discard {
                keep_group(project_id, group, actor, now).await?;
            }

            hide(group.id, now).await?;
        }

        let deleted: Vec<IssueId> = groups.into_iter().map(|group| group.id).collect();

        if !deleted.is_empty() {
            remember_the_first_delete(project_id, now).await?;
            change_state::forget_totals_after_commit(project_id).await?;
            alert_incidents::close(&deleted).await?;
        }

        Ok(deleted)
    })
    .await?;

    // The activity goes away with the issue, so the server log keeps who did it. It has no title: a
    // person can delete an issue because of the text in its title.
    for issue_id in &deleted {
        tracing::info!(%issue_id, %project_id, user_id = %actor.id, discard, "A user deleted an issue.");
    }

    // The issues are gone for each person, so an error here must not say that the delete failed.
    if !deleted.is_empty()
        && let Err(error) = purge_issues::start().await
    {
        tracing::error!(%error, %project_id, "The purge of the deleted issues did not start. The daily prune starts it.");
    }

    Ok(deleted.len())
}

/// The purge removes the issues, so the project keeps the time of its first delete: a project with no
/// issue left is not a new project. `updated_at` stays, because the ingest reads the projects again when
/// it changes.
async fn remember_the_first_delete(id: ProjectId, now: civil::DateTime) -> laravel::Result<()> {
    db::table("projects")
        .filter(col("id").eq(id) & col("issues_deleted_at").is_null())
        .update(values! { issues_deleted_at: now })
        .await?;

    Ok(())
}

/// Hides the issue. The fingerprint is unique in the project and cannot be null, so the row gets a
/// text that no event has.
async fn hide(id: IssueId, now: civil::DateTime) -> laravel::Result<()> {
    db::table("issues")
        .filter(col("id").eq(id))
        .update(
            Values::new()
                .set("deleted_at", now)
                .set("status", Issue::DELETED_STATUS)
                .set("fingerprint", format!("deleted:{id}"))
                .set("secondary_hash", None::<String>)
                .set("updated_at", now),
        )
        .await?;

    Ok(())
}

/// Adds the group to `discarded_groups`. The table can have the fingerprint already, when the project
/// stopped and started a discard at the same time. The first row then stays.
async fn keep_group(project_id: ProjectId, group: &Group, actor: &User, now: civil::DateTime) -> laravel::Result<()> {
    db::table("discarded_groups")
        .insert_or_ignore(values! {
            project_id: project_id,
            fingerprint: group.fingerprint.as_str(),
            secondary_hash: group.secondary_hash.as_deref(),
            grouping_version: group.grouping_version,
            title: group.title.as_str(),
            culprit: group.culprit.as_deref(),
            level: group.level.as_str(),
            platform: group.platform.as_deref(),
            discarded_by_user_id: actor.id,
            created_at: now,
        })
        .await?;

    Ok(())
}
