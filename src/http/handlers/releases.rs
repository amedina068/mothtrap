//! The releases of a project with the first event, the last event and the new issues of each
//! release, 25 on a page, newest first.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::models::{Project, Release, User};
use crate::queries::release_summary;
use crate::services::{page, project_access};

/// `GET /projects/{project}/releases`.
pub async fn index(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Page> {
    project_access::view(&user, &project).await?;

    let releases = Release::query()
        .filter(Release::project_id.eq(project.id))
        .order_by(Release::id.desc())
        .paginate(page::PER_PAGE)
        .await?;
    let rows = release_summary::for_releases(project.id, releases.items().to_vec()).await?;

    Ok(inertia::render(
        "releases/Index",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            releases => page::from_offset(&releases, rows),
        },
    ))
}
