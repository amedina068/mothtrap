//! The reads of the client keys of a project. Only the Mothtrap keys count: the rows of kind
//! `sentry` and `rollbar` of v0.8.0 and older stay in the table, but no route accepts them, so no
//! page shows them.

use crate::models::{KeyKind, ProjectId, ProjectKey};

/// The Mothtrap keys of the project, oldest first.
pub async fn for_project(project_id: ProjectId) -> laravel::Result<Vec<ProjectKey>> {
    ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project_id) & ProjectKey::kind.eq(KeyKind::Rustybar))
        .order_by(ProjectKey::id.asc())
        .get()
        .await
}

/// The Mothtrap key of the project, or `None` for a key of another project or an old key.
pub async fn find(project_id: ProjectId, key_id: i64) -> laravel::Result<Option<ProjectKey>> {
    ProjectKey::query()
        .filter(
            ProjectKey::project_id.eq(project_id) & ProjectKey::id.eq(key_id) & ProjectKey::kind.eq(KeyKind::Rustybar),
        )
        .first()
        .await
}
