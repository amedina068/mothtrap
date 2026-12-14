use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde::Serialize;
use serde_json::json;

use crate::models::{Project, Role, User};
use crate::queries::project_stats::{self, ProjectStats};
use crate::services::current_organization;

/// The fields of a project card. A list of fields, not the model, so a new column never reaches
/// the page.
#[derive(Debug, Serialize)]
struct ProjectCard {
    id: i64,
    name: String,
    slug: String,
    platform: Option<String>,
}

/// `GET /projects`: the project list of the organization. The counts come in a second request.
/// If a count query fails, the page shows the cards with an error and a retry button.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let Some(membership) = current_organization::for_user(&user).await? else {
        return Ok(inertia::render(
            "projects/Index",
            props! {
                projects => Vec::<ProjectCard>::new(),
                stats => Vec::<ProjectStats>::new(),
                can => json!({ "create": false }),
            },
        ));
    };

    let projects = Project::query()
        .filter(Project::organization_id.eq(membership.organization.id))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let ids: Vec<i64> = projects.iter().map(|project| project.id).collect();
    let cards: Vec<ProjectCard> = projects
        .into_iter()
        .map(|project| ProjectCard {
            id: project.id,
            name: project.name,
            slug: project.slug,
            platform: project.platform,
        })
        .collect();

    Ok(inertia::render(
        "projects/Index",
        props! {
            projects => cards,
            if ids.is_empty() {
                stats => Vec::<ProjectStats>::new(),
            } else {
                stats => inertia::defer(async move || project_stats::for_projects(ids).await).rescue(),
            }
            can => json!({ "create": membership.has_role(Role::Admin) }),
        },
    ))
}
