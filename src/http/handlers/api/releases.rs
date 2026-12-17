//! `GET /api/v1/projects/{project}/releases`: the releases of a project, newest first.

use laravel::prelude::*;

use super::bad_cursor;
use super::projects::PageQuery;
use crate::models::ProjectId;
use crate::queries::{keyset_pages, release_summary};
use crate::services::api_tokens::ApiToken;
use crate::services::page;

/// Each release with its first and last stored event, its count of stored events and its count
/// of new issues.
pub async fn index(
    token: ApiToken,
    Params(project_id): Params<ProjectId>,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    let (project, _) = super::project(&token, project_id).await?;
    let page = keyset_pages::releases(
        project.id,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let rows = release_summary::for_releases(project.id, page.items.clone()).await?;

    Ok(Json(page.into_page(rows)).into_response())
}
