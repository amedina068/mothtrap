use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::actions::create_project::create_project_with_keys;
use crate::http::access::{NotAuthorized, OrganizationManager};
use crate::http::handlers::{first_event, project_keys};
use crate::http::toast_success;
use crate::models::{ProjectId, Role, User};
use crate::queries;
use crate::queries::project_stats::{self, ProjectStats};
use crate::services::current_organization;
use crate::services::platforms::{self, Platform};
use crate::services::project_access::ProjectMember;

/// The form of a new project. The `OrganizationManager` argument of `store` checks
/// `OrganizationPolicy::createProject`: an admin or an owner of the current organization.
#[laravel::input]
#[validate(authenticated)]
pub struct NewProject {
    #[validate(required, max_length(255), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: String,
    /// With no platform, the first event sets it (`ingest::store`).
    pub platform: Option<Platform>,
}

/// The fields of a project card. A list of fields, not the model, so a new column never reaches
/// the page.
#[derive(Debug, Serialize)]
struct ProjectCard {
    id: ProjectId,
    name: String,
    slug: String,
    platform: Option<String>,
}

/// `GET /projects`: the projects of the organization that the user can open. The counts come in a second request.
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

    let projects = queries::projects::visible_in_organization(membership.organization.id, user.id).await?;
    let ids: Vec<ProjectId> = projects.iter().map(|project| project.id).collect();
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

/// `GET /projects/create`.
pub async fn create(_manager: OrganizationManager) -> laravel::Result<Page> {
    Ok(inertia::render(
        "projects/Create",
        props! {
            platforms => platforms::options(),
        },
    ))
}

/// `POST /projects`: creates the project with its keys, and opens its first-run page. The flash
/// shows the new server key there one time. A role below admin gets the 403 "This action is
/// unauthorized.", as the form check of the PHP app answered.
pub async fn store(
    membership: OrganizationManager<NotAuthorized>,
    Valid(form): Valid<NewProject>,
) -> laravel::Result<Redirect> {
    let platform = form.platform.map(Platform::as_str);
    let created = create_project_with_keys(&membership.organization, form.name.trim(), platform).await?;
    let project = created.project;
    project_keys::flash_server_token(&created.server_key.key, &created.server_key.value)?;

    toast_success(format!("Project {} created.", project.name))?;

    Ok(redirect!(first_event::show, &project))
}

/// `GET /projects/{project}`: the issues are the home page of a project.
pub async fn show(member: ProjectMember) -> laravel::Result<Redirect> {
    Ok(Redirect::to(format!("/projects/{}/issues", member.project.id)))
}
