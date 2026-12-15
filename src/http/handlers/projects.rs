use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;
use serde::Serialize;
use serde_json::json;

use crate::actions::create_project::create_project;
use crate::http::handlers::first_event;
use crate::http::toast_success;
use crate::models::{Project, Role, User};
use crate::queries::project_stats::{self, ProjectStats};
use crate::services::{current_organization, platforms, project_access};

#[laravel::input]
pub struct NewProject {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(
        required,
        one_of("laravel", "php", "javascript", "vue", "react", "node", "python", "other")
    )]
    pub platform: String,
}

impl ValidatesRequest for NewProject {
    /// `OrganizationPolicy::createProject`: an admin or an owner of the current organization.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let user: User = request.user().await?.or_abort(404)?;

        can_create(&user).await
    }
}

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
        .filter(Project::organization_id.eq(membership.organization.id) & Project::is_live())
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

/// `GET /projects/create`.
pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    if !can_create(&user).await? {
        laravel::abort!(403);
    }

    Ok(inertia::render(
        "projects/Create",
        props! {
            platforms => platforms::options(),
        },
    ))
}

/// `POST /projects`: creates the project with its keys, and opens its first-run page.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<NewProject>,
) -> laravel::Result<Redirect> {
    let membership = current_organization::for_user_or_fail(&user).await?;
    let project = create_project(&membership.organization, form.name.trim(), Some(&form.platform)).await?;

    toast_success(format!("Project {} created.", project.name))?;

    Ok(redirect!(first_event::show, &project))
}

/// `GET /projects/{project}`: the issues are the home page of a project.
pub async fn show(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Redirect> {
    project_access::view(&user, &project).await?;

    Ok(Redirect::to(format!("/projects/{}/issues", project.id)))
}

/// Whether the user can create a project in the current organization. A user with no organization
/// gets 404.
async fn can_create(user: &User) -> laravel::Result<bool> {
    let membership = current_organization::for_user_or_fail(user).await?;

    Ok(membership.has_role(Role::Admin))
}
