//! `GET /api/v1/projects/{project}/releases`: the releases of a project, newest first.
//! `GET /api/v1/projects/{project}/releases/{release}/deploys`: the deploys of one release, newest
//! first.

use laravel::prelude::*;

use serde::Deserialize;

use super::bad_cursor;
use super::projects::PageQuery;
use crate::http::access::ApiProject;
use crate::queries::{deploys, keyset_pages, release_summary};
use crate::services::page;

/// Each release with its first and last stored event, its count of stored events and its count
/// of new issues.
pub async fn index(ApiProject { member, .. }: ApiProject, Query(query): Query<PageQuery>) -> laravel::Result<Response> {
    let project = member.project;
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

/// The `{release}` of the route: the id of the release in the project.
#[derive(Deserialize)]
pub struct ReleaseParam {
    release: i64,
}

/// The deploys of the release, newest first, with the commit link of each deploy. A release of
/// another project answers 404.
pub async fn deploys(
    ApiProject { member, .. }: ApiProject,
    Params(ReleaseParam { release }): Params<ReleaseParam>,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    let project = member.project;
    let release = deploys::find_release(project.id, release)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let page = keyset_pages::deploys(
        project.id,
        release.id,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let rows = deploys::rows(project.id, &release, page.items.clone()).await?;

    Ok(Json(page.into_page(rows)).into_response())
}
