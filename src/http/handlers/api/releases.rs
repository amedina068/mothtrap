//! `GET /api/v1/projects/{project}/releases`: the releases of a project, newest first.

use laravel::db::{self, col};
use laravel::prelude::*;

use super::bad_cursor;
use super::projects::PageQuery;
use crate::models::Release;
use crate::queries::release_summary;
use crate::services::api_tokens::ApiToken;
use crate::services::page::{self, CursorValue, Keyset, Order};

/// Each release with its first and last stored event, its count of stored events and its count
/// of new issues.
pub async fn index(
    token: ApiToken,
    Params(project_id): Params<u64>,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    let (project, _) = super::project(&token, project_id).await?;
    let builder = db::table("releases")
        .select(["releases.*"])
        .filter(col("releases.project_id").eq(project.id));
    let page = Keyset::new([Order::integer("releases.id", "id", true)])
        .paginate::<Release>(
            builder,
            page::per_page(query.per_page.as_deref()),
            query.cursor.as_deref(),
            |release| vec![CursorValue::Integer(release.id)],
        )
        .await?
        .map_err(|_| bad_cursor())?;
    let rows = release_summary::for_releases(project.id, page.items.clone()).await?;

    Ok(Json(page.into_page(rows)).into_response())
}
