//! The reads of the environments of a project.

use crate::models::{Environment, ProjectId};

/// The environments of the project, by name, hidden ones included.
pub async fn for_project(project_id: ProjectId) -> laravel::Result<Vec<Environment>> {
    Environment::query()
        .filter(Environment::project_id.eq(project_id))
        .order_by(Environment::name.asc())
        .get()
        .await
}

/// The names of the visible environments of the project, by name.
pub async fn visible_names(project_id: ProjectId) -> laravel::Result<Vec<String>> {
    Environment::query()
        .filter(Environment::project_id.eq(project_id) & Environment::is_hidden.eq(false))
        .order_by(Environment::name.asc())
        .pluck(Environment::name)
        .await
}

/// The environment of the project, or `None` for an environment of another project.
pub async fn find(project_id: ProjectId, environment_id: i64) -> laravel::Result<Option<Environment>> {
    Environment::query()
        .filter(Environment::project_id.eq(project_id) & Environment::id.eq(environment_id))
        .first()
        .await
}
