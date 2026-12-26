//! The reads of the environments of a project.

use laravel::db;

use crate::models::{Environment, ProjectId};

/// The most environments of a page. The browser key of a project is public, so a person can send a
/// new environment with each event. A page has the oldest ones, so the real environments stay.
const MOST: u64 = 500;

/// The environments of a page, by name, and the number of the others.
pub struct Environments {
    pub rows: Vec<Environment>,
    pub omitted: u64,
}

/// The environments of the project, hidden ones included.
pub async fn for_project(project_id: ProjectId) -> laravel::Result<Environments> {
    page(
        Environment::query().filter(Environment::project_id.eq(project_id)),
        MOST,
    )
    .await
}

/// The environments of the project that are not hidden.
pub async fn visible(project_id: ProjectId) -> laravel::Result<Environments> {
    visible_up_to(project_id, MOST).await
}

/// Like `visible`, with at most `most` rows.
pub async fn visible_up_to(project_id: ProjectId, most: u64) -> laravel::Result<Environments> {
    let query = Environment::query().filter(Environment::project_id.eq(project_id) & Environment::is_hidden.eq(false));

    page(query, most).await
}

async fn page(query: db::Builder<Environment>, most: u64) -> laravel::Result<Environments> {
    let total = query.clone().count().await?;
    let mut rows = query.order_by(Environment::id.asc()).limit(most).get().await?;
    rows.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(Environments {
        omitted: total.saturating_sub(rows.len() as u64),
        rows,
    })
}

/// The environment of the project, or `None` for an environment of another project.
pub async fn find(project_id: ProjectId, environment_id: i64) -> laravel::Result<Option<Environment>> {
    Environment::query()
        .filter(Environment::project_id.eq(project_id) & Environment::id.eq(environment_id))
        .first()
        .await
}
