//! The source maps of a project:
//!
//! - `POST /api/v1/projects/{project}/source-maps`: upload the maps of a release.
//! - `GET /api/v1/projects/{project}/releases/{release}/source-maps`: the maps of a release.
//! - `DELETE /api/v1/projects/{project}/source-maps/{source_map}`: remove one map.
//!
//! No route serves the content of a map: a map holds source code.

use laravel::http::UploadedFile;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::projects::PageQuery;
use super::{bad_cursor, json_with_status};
use crate::actions::source_maps;
use crate::http::access::ApiProject;
use crate::models::{Release, SourceMap};
use crate::queries::keyset_pages;
use crate::services::page;
use crate::services::source_maps::DEFAULT_URL_PREFIX;

/// The fields of an upload: the release version, the prefix of the names and 1 to 20 files.
#[laravel::input]
#[validate(anyone)]
pub struct NewSourceMaps {
    #[validate(required, max_length(200))]
    pub release: String,
    #[validate(max_length(512))]
    pub url_prefix: Option<String>,
    #[validate(required, min_items(1), max_items(20))]
    pub files: Vec<UploadedFile>,
}

/// Stores the maps in the release. The name of each map is `url_prefix` (default `~/`) and the
/// file name of the part. The answer has the release and the stored maps.
pub async fn store(
    ApiProject { member, .. }: ApiProject,
    Valid(input): Valid<NewSourceMaps>,
) -> laravel::Result<Response> {
    let prefix = input.url_prefix.as_deref().unwrap_or(DEFAULT_URL_PREFIX);
    let uploaded = source_maps::upload(&member.project, &input.release, prefix, &input.files).await?;
    let files: Vec<Value> = uploaded.maps.iter().map(SourceMap::fields).collect();

    Ok(json_with_status(
        StatusCode::CREATED,
        json!({
            "data": {
                "release": { "id": uploaded.release.id, "version": uploaded.release.version },
                "files": files,
            }
        }),
    ))
}

/// The `{release}` of the route: the id of the release in the project.
#[derive(Deserialize)]
pub struct ReleaseParam {
    release: i64,
}

/// The maps of the release, by name. A release of another project answers 404.
pub async fn index(
    ApiProject { member, .. }: ApiProject,
    Params(ReleaseParam { release }): Params<ReleaseParam>,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    let release = Release::query()
        .filter(Release::id.eq(release) & Release::project_id.eq(member.project.id))
        .first()
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let page = keyset_pages::source_maps(
        release.id,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let rows: Vec<Value> = page.items.iter().map(SourceMap::fields).collect();

    Ok(Json(page.into_page(rows)).into_response())
}

/// The `{source_map}` of the route: the id of the map.
#[derive(Deserialize)]
pub struct SourceMapParam {
    source_map: i64,
}

/// Removes the map. A map of another project answers 404.
pub async fn destroy(
    ApiProject { member, .. }: ApiProject,
    Params(SourceMapParam { source_map }): Params<SourceMapParam>,
) -> laravel::Result<Response> {
    source_maps::delete(member.project.id, source_map).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}
