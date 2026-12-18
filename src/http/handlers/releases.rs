//! The releases of a project with the first event, the last event, the new issues and the last
//! deploy of each release, 25 on a page, newest first. The page of one release shows its commit and
//! its deploys.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::models::{Deploy, SourceMap};
use crate::queries::{deploys, release_summary};
use crate::services::project_access::ProjectMember;
use crate::services::{code_links, page, release_commits};
use crate::support::utc;

/// The `{release}` of the route: the id of the release. The route parses it before the access
/// check, so a value that is not a number answers 404.
#[derive(Deserialize)]
pub struct ReleaseParam {
    release: i64,
}

/// `GET /projects/{project}/releases`.
pub async fn index(ProjectMember { project, .. }: ProjectMember) -> laravel::Result<Page> {
    let releases = release_summary::releases_page(project.id).await?;
    let rows = release_summary::for_releases(project.id, releases.items().to_vec()).await?;

    Ok(inertia::render(
        "releases/Index",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            releases => page::from_offset(&releases, rows),
        },
    ))
}

/// `GET /projects/{project}/releases/{release}`: the commit of the release and its deploys, newest
/// first, 25 on a page. A release of another project answers 404.
pub async fn show(
    Params(ReleaseParam { release }): Params<ReleaseParam>,
    ProjectMember { project, .. }: ProjectMember,
) -> laravel::Result<Page> {
    let release = deploys::find_release(project.id, release)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let paginator = Deploy::query()
        .filter(Deploy::project_id.eq(project.id) & Deploy::release_id.eq(release.id))
        .order_by(Deploy::deployed_at.desc())
        .order_by(Deploy::id.desc())
        .paginate(page::PER_PAGE)
        .await?;
    let rows = deploys::rows(project.id, &release, paginator.items().to_vec()).await?;

    let link = code_links::link_for(project.id).await?;
    let commit = release_commits::for_release(project.id, &release.version)
        .await?
        .map(|commit| {
            let repository = release
                .commit_repository
                .clone()
                .filter(|_| release.commit_sha.is_some());
            json!({
                "url": link
                    .as_ref()
                    .and_then(|link| deploys::commit_url(link, &commit.sha, repository.as_deref())),
                "sha": commit.sha,
                "source": commit.source.as_str(),
                "repository": repository,
            })
        });

    Ok(inertia::render(
        "releases/Show",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            release => json!({
                "id": release.id,
                "version": release.version,
                "created_at": utc::iso_opt(release.created_at),
                "released_at": utc::iso_opt(release.released_at),
                "commit": commit,
            }),
            deploys => page::from_offset(&paginator, rows),
            sourceMaps => source_maps(release.id).await?,
        },
    ))
}

/// The most source maps that the release page lists.
const SOURCE_MAP_ROWS: usize = 200;

/// The source maps of the release, by name: at most 200 rows, the count and the total size. The
/// content of a map never leaves the server.
async fn source_maps(release_id: i64) -> laravel::Result<serde_json::Value> {
    let maps = SourceMap::query()
        .filter(SourceMap::release_id.eq(release_id))
        .order_by(SourceMap::name.asc())
        .order_by(SourceMap::id.asc())
        .get()
        .await?;
    let total_size: i64 = maps.iter().map(|map| map.size).sum();
    let rows: Vec<serde_json::Value> = maps.iter().take(SOURCE_MAP_ROWS).map(SourceMap::fields).collect();

    Ok(json!({ "data": rows, "total": maps.len(), "total_size": total_size }))
}
