//! Stops a discard. The next event of the group makes a new issue. The delete of an issue with
//! "discard" starts it (`actions::issues::delete`).

use laravel::db::{self, col};

use crate::models::{DiscardedGroup, Project, User};
use crate::services::project_access;

/// Removes the group from the list, and returns it. The actor must be an admin or an owner, as for the
/// delete of an issue. Else 403. A group of another project is 404.
pub async fn stop(project: &Project, group_id: i64, actor: &User) -> laravel::Result<DiscardedGroup> {
    let role = project_access::role_in(actor.id, project).await?;
    if role.is_none_or(|role| role < project_access::MANAGE) {
        laravel::abort!(403);
    }

    let Some(group) = DiscardedGroup::query()
        .filter(DiscardedGroup::id.eq(group_id) & DiscardedGroup::project_id.eq(project.id))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };

    db::table("discarded_groups")
        .filter(col("id").eq(group.id))
        .delete()
        .await?;
    tracing::info!(
        group_id = group.id,
        project_id = %project.id,
        user_id = %actor.id,
        events = group.events,
        "A user stopped the discard of a group."
    );

    Ok(group)
}
