//! The settings of a project: the name, the platform, the retention, the rate limit, the PII
//! rules, the hidden environments and the delete. The grouping version is read-only.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidatesRequest, invalid};
use serde_json::{Value, json};

use crate::actions::delete_project;
use crate::actions::update_project::{self, Settings};
use crate::http::handlers::projects;
use crate::http::toast_success;
use crate::models::{Environment, Project, User};
use crate::services::platforms::{self, Platform};
use crate::services::project_access;

#[laravel::input]
pub struct UpdateSettings {
    #[validate(required, max_length(255))]
    pub name: String,
    pub platform: Option<Platform>,
    #[validate(required, min_value(1), max_value(3650))]
    pub event_retention_days: i16,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Option<i32>,
    #[validate(required)]
    pub scrub_defaults: bool,
    #[validate(
        present,
        max_items(50),
        each(
            required,
            max_length(64),
            regex(r"\A[A-Za-z0-9_.\-]+\z")
                .message("A PII key word can have letters, numbers, \"_\", \"-\" and \".\" only."),
        ),
    )]
    pub scrub_rules: Vec<String>,
}

impl ValidatesRequest for UpdateSettings {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        project_access::authorize_request(request, project_access::MANAGE).await
    }
}

#[laravel::input]
pub struct UpdateEnvironment {
    #[validate(required)]
    pub is_hidden: bool,
}

impl ValidatesRequest for UpdateEnvironment {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        project_access::authorize_request(request, project_access::MANAGE).await
    }
}

/// The user types the project name to confirm the delete.
#[laravel::input]
pub struct DeleteProject {
    #[validate(required)]
    pub confirm_name: String,
}

impl ValidatesRequest for DeleteProject {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        project_access::authorize_request(request, project_access::MANAGE).await
    }
}

/// `GET /projects/{project}/settings`.
pub async fn edit(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Page> {
    let role = project_access::view(&user, &project).await?;

    let environments: Vec<Value> = Environment::query()
        .filter(Environment::project_id.eq(project.id))
        .order_by(Environment::name.asc())
        .get()
        .await?
        .into_iter()
        .map(
            |environment| json!({ "id": environment.id, "name": environment.name, "is_hidden": environment.is_hidden }),
        )
        .collect();
    let scrub_rules = project
        .scrub_rules
        .clone()
        .filter(Value::is_array)
        .unwrap_or_else(|| json!([]));
    let manage = role >= project_access::MANAGE;

    Ok(inertia::render(
        "projects/Settings",
        props! {
            project => json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "platform": project.platform,
                "event_retention_days": project.event_retention_days,
                "rate_limit_per_minute": project.rate_limit_per_minute,
                "scrub_defaults": project.scrub_defaults,
                "scrub_rules": scrub_rules,
                "grouping_version": project.grouping_version,
            }),
            platforms => platforms::options(),
            environments,
            can => json!({ "update": manage, "delete": manage }),
        },
    ))
}

/// `PATCH /projects/{project}/settings`.
pub async fn update(mut project: Project, Valid(form): Valid<UpdateSettings>) -> laravel::Result<Redirect> {
    update_project::update_settings(
        &mut project,
        Settings {
            name: form.name,
            platform: form.platform.map(|platform| platform.as_str().to_owned()),
            event_retention_days: form.event_retention_days,
            rate_limit_per_minute: form.rate_limit_per_minute,
            scrub_defaults: form.scrub_defaults,
            scrub_rules: form.scrub_rules,
        },
    )
    .await?;

    toast_success("Project settings saved.")?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/environments/{environment}`: hides an environment from the filters,
/// or shows it again. No toast.
pub async fn environment(
    Params((project_id, environment_id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateEnvironment>,
) -> laravel::Result<Redirect> {
    let mut environment = Environment::query()
        .filter(Environment::project_id.eq(project_id) & Environment::id.eq(environment_id))
        .first()
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    update_project::set_environment_hidden(&mut environment, form.is_hidden).await?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}`. The project disappears at once, and a job deletes its rows.
pub async fn destroy(project: Project, Valid(form): Valid<DeleteProject>) -> laravel::Result<Redirect> {
    if form.confirm_name != project.name {
        invalid!(confirm_name => "Type the project name to delete the project.");
    }

    delete_project::start_delete(&project).await?;
    toast_success(format!("Project {} deleted.", project.name))?;

    Ok(redirect!(projects::index))
}
