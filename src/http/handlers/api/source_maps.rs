//! The source maps of a project:
//!
//! - `POST /api/v1/projects/{project}/source-maps`: upload the maps of a release, or of a build with
//!   debug ids and no release.
//! - `POST /api/v1/projects/{project}/source-maps/missing`: the maps that a build must upload.
//! - `GET /api/v1/projects/{project}/source-maps`: the maps with no release.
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
use crate::actions::source_maps::{self, KnownMap};
use crate::http::access::ApiProject;
use crate::models::{Release, SourceMap};
use crate::queries::keyset_pages::{self, MapsOf};
use crate::services::page;
use crate::services::source_maps::DEFAULT_URL_PREFIX;

/// The fields of an upload: the release version, the prefix of the names and 1 to 20 files. With no
/// release, each map needs a debug id.
#[laravel::input]
#[validate(anyone)]
pub struct NewSourceMaps {
    #[validate(max_length(200))]
    pub release: Option<String>,
    #[validate(max_length(512))]
    pub url_prefix: Option<String>,
    #[validate(required, min_items(1), max_items(20))]
    pub files: Vec<UploadedFile>,
}

/// Stores the maps. The name of each map is `url_prefix` (default `~/`) and the file name of the part.
/// The answer has the release or null, the stored maps, and the number of old maps that made room.
pub async fn store(
    ApiProject { member, .. }: ApiProject,
    Valid(input): Valid<NewSourceMaps>,
) -> laravel::Result<Response> {
    let prefix = input.url_prefix.as_deref().unwrap_or(DEFAULT_URL_PREFIX);
    let uploaded = source_maps::upload(&member.project, input.release.as_deref(), prefix, &input.files).await?;
    let files: Vec<Value> = uploaded.maps.iter().map(SourceMap::fields).collect();

    Ok(json_with_status(
        StatusCode::CREATED,
        json!({
            "data": {
                "release": uploaded.release.map(|release| json!({ "id": release.id, "version": release.version })),
                "files": files,
                "removed": uploaded.removed,
            }
        }),
    ))
}

/// The maps of a build: 1 to 1,000.
#[laravel::input]
#[validate(anyone)]
pub struct BuildMaps {
    #[validate(required, min_items(1), max_items(1000))]
    pub maps: Vec<BuildMap>,
}

/// The debug id of a map and the SHA-256 of its content.
#[laravel::input]
pub struct BuildMap {
    #[validate(
        required,
        regex(r"\A[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}\z").message("The debug id is not a UUID.")
    )]
    pub debug_id: String,
    #[validate(
        required,
        regex(r"\A[0-9A-Fa-f]{64}\z").message("The SHA-256 has 64 hexadecimal characters.")
    )]
    pub sha256: String,
}

/// The debug ids that the project does not have with the same content. A build uploads only these maps.
/// The other maps count as used now.
pub async fn missing(
    ApiProject { member, .. }: ApiProject,
    Valid(input): Valid<BuildMaps>,
) -> laravel::Result<Response> {
    let maps: Vec<KnownMap> = input
        .maps
        .into_iter()
        .map(|map| KnownMap {
            debug_id: map.debug_id,
            sha256: map.sha256,
        })
        .collect();
    let missing = source_maps::missing(member.project.id, &maps).await?;

    Ok(Json(json!({ "data": { "missing": missing } })).into_response())
}

/// The maps of the project with no release, by name.
pub async fn index_with_no_release(
    ApiProject { member, .. }: ApiProject,
    Query(query): Query<PageQuery>,
) -> laravel::Result<Response> {
    list(MapsOf::NoRelease(member.project.id), &query).await
}

async fn list(maps: MapsOf, query: &PageQuery) -> laravel::Result<Response> {
    let page = keyset_pages::source_maps(maps, page::per_page(query.per_page.as_deref()), query.cursor.as_deref())
        .await?
        .map_err(|_| bad_cursor())?;
    let rows: Vec<Value> = page.items.iter().map(SourceMap::fields).collect();

    Ok(Json(page.into_page(rows)).into_response())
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

    list(MapsOf::Release(release.id), &query).await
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
