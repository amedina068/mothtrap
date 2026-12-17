//! The reads of the projects of an organization.

use crate::models::{OrganizationId, Project};

/// The live projects of the organization, by name. A project with a delete in progress is not in
/// the list.
pub async fn live_of_organization(organization_id: OrganizationId) -> laravel::Result<Vec<Project>> {
    Project::query()
        .filter(Project::organization_id.eq(organization_id) & Project::is_live())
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
