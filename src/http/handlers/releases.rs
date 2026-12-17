//! The releases of a project with the first event, the last event and the new issues of each
//! release, 25 on a page, newest first.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::models::{Project, User};
use crate::queries::release_summary;
use crate::services::{page, project_access};

/// `GET /projects/{project}/releases`.
pub async fn index(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Page> {
    project_access::view(&user, &project).await?;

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
