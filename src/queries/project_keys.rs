//! The reads of the client keys of a project.

use crate::models::ProjectKey;

/// The keys of the project: the Sentry keys first, then the Rollbar tokens, each oldest first.
pub async fn for_project(project_id: i64) -> laravel::Result<Vec<ProjectKey>> {
    ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project_id))
        .order_by(ProjectKey::kind.asc())
        .order_by(ProjectKey::id.asc())
        .get()
        .await
}

/// The key of the project, or `None` for a key of another project.
pub async fn find(project_id: i64, key_id: i64) -> laravel::Result<Option<ProjectKey>> {
    ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project_id) & ProjectKey::id.eq(key_id))
        .first()
        .await
}
