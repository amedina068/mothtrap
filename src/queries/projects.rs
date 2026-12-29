//! The reads of the projects of an organization.

use laravel::db;

use crate::models::{OrganizationId, Project, ProjectId, UserId};
use crate::services::project_access;

/// The live projects of the organization that the user can open, by name. A project with a delete in
/// progress is not in the list.
pub async fn visible_in_organization(organization_id: OrganizationId, viewer: UserId) -> laravel::Result<Vec<Project>> {
    Project::query()
        .filter(Project::organization_id.eq(organization_id) & Project::is_live() & project_access::visible_to(viewer))
        .order_by(Project::name.asc())
        .get()
        .await
}

/// The oldest project of the organization.
pub async fn first_of_organization(organization_id: OrganizationId) -> laravel::Result<Option<Project>> {
    Project::query()
        .filter(Project::organization_id.eq(organization_id))
        .order_by(Project::id.asc())
        .first()
        .await
}

#[derive(db::FromRow)]
struct ProjectRow {
    id: ProjectId,
}

/// The projects of the organization that have an issue, or that had one until a person deleted it. Each
/// `EXISTS` reads one row of the `project_id` index of the issues table, so the number of the issues has
/// no effect.
pub async fn with_a_first_issue(organization_id: OrganizationId) -> laravel::Result<Vec<ProjectId>> {
    let rows = db::query!(
        "SELECT id FROM projects WHERE organization_id = {organization_id} AND (issues_deleted_at IS NOT NULL \
         OR EXISTS (SELECT 1 FROM issues WHERE issues.project_id = projects.id AND issues.deleted_at IS NULL))"
    )
    .select_as::<ProjectRow>()
    .await?;

    Ok(rows.into_iter().map(|row| row.id).collect())
}
