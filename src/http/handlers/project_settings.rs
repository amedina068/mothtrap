//! The settings of a project: the name, the platform, the retention, the rate limit, the PII
//! rules, the hidden environments, the repository link and the delete. The grouping version is
//! read-only.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::delete_project;
use crate::actions::update_project::{self, Settings};
use crate::http::access::ProjectManager;
use crate::http::handlers::projects;
use crate::http::toast_success;
use crate::integrations::github::client;
use crate::integrations::github::tokens::{self, Scope};
use crate::models::{GithubApp, GithubInstallation, OrganizationId, ProjectId};
use crate::queries;
use crate::services::code_links;
use crate::services::platforms::{self, Platform};
use crate::services::project_access::{self, ProjectMember};

#[laravel::input]
#[validate(authenticated)]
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

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateEnvironment {
    #[validate(required)]
    pub is_hidden: bool,
}

/// The `{environment}` of the route. The route parses it before the access check, so a value
/// that is not a number answers 404 for each role.
#[derive(Deserialize)]
pub struct EnvironmentParam {
    environment: i64,
}

/// The user types the project name to confirm the delete.
#[laravel::input]
#[validate(authenticated)]
pub struct DeleteProject {
    #[validate(required)]
    pub confirm_name: String,
}

/// `GET /projects/{project}/settings`.
pub async fn edit(ProjectMember { project, role }: ProjectMember) -> laravel::Result<Page> {
    let environments: Vec<Value> = queries::environments::for_project(project.id)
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
    let project_id = project.id;
    let organization_id = project.organization_id;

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
            repository => inertia::defer(async move || repository(project_id).await),
            github => inertia::defer(async move || github_repositories(organization_id, manage).await).group("github"),
            can => json!({ "update": manage, "delete": manage }),
        },
    ))
}

/// The repository link of the project and the preview of its code links. Both are null when the
/// project has no link. Each member can read it: it holds no secret.
async fn repository(project_id: ProjectId) -> laravel::Result<Value> {
    let Some(link) = code_links::link_for(project_id).await? else {
        return Ok(json!({ "link": null, "preview": null }));
    };
    let preview = code_links::preview(&link).await?;

    Ok(json!({
        "link": {
            "web_url": link.web_url,
            "owner": link.owner,
            "name": link.name,
            "default_branch": link.default_branch,
            "source_root": link.source_root,
            "strip_prefixes": link.strip_prefixes.0,
            "github_repository_id": link.github_repository_id,
            "github_installation_id": link.github_installation_id,
            "access_lost": link.access_lost_at.is_some(),
        },
        "preview": preview,
    }))
}

/// The repositories of the active GitHub installations of the organization, for the repository
/// picker. Null for a member, and when the organization has no installation. A failed GitHub call
/// gives the error text of that installation, so the typed input still works.
async fn github_repositories(organization_id: OrganizationId, manage: bool) -> laravel::Result<Value> {
    if !manage {
        return Ok(Value::Null);
    }

    let installations: Vec<GithubInstallation> = GithubInstallation::query()
        .filter(GithubInstallation::organization_id.eq(organization_id))
        .order_by(GithubInstallation::id.asc())
        .get()
        .await?
        .into_iter()
        .filter(GithubInstallation::is_active)
        .collect();

    if installations.is_empty() {
        return Ok(Value::Null);
    }

    let mut rows = Vec::new();

    for installation in installations {
        let Some(app) = GithubApp::find(installation.github_app_id).await? else {
            continue;
        };
        let answer = tokens::with_token(&app, &installation, &Scope::all_repositories_metadata(), |token| {
            let app = &app;

            async move { client::installation_repositories(app, &token).await }
        })
        .await;
        let (repositories, error) = match answer {
            Ok(repositories) => (
                repositories
                    .into_iter()
                    .map(|repository| {
                        json!({
                            "id": repository.id,
                            "owner": repository.owner.login,
                            "name": repository.name,
                            "full_name": repository.full_name,
                            "default_branch": repository.default_branch.unwrap_or_else(|| "main".to_owned()),
                            "private": repository.private,
                        })
                    })
                    .collect::<Vec<_>>(),
                None,
            ),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };

        rows.push(json!({
            "id": installation.id,
            "account_login": installation.account_login,
            "web_url": app.web_url,
            "repositories": repositories,
            "error": error,
        }));
    }

    Ok(json!({ "installations": rows }))
}

/// `PATCH /projects/{project}/settings`.
pub async fn update(manager: ProjectManager, Valid(form): Valid<UpdateSettings>) -> laravel::Result<Redirect> {
    let mut project = manager.into_project();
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
    Params(EnvironmentParam { environment }): Params<EnvironmentParam>,
    manager: ProjectManager,
    Valid(form): Valid<UpdateEnvironment>,
) -> laravel::Result<Redirect> {
    let mut environment = queries::environments::find(manager.project.id, environment)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    update_project::set_environment_hidden(&mut environment, form.is_hidden).await?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}`. The project disappears at once, and a job deletes its rows.
pub async fn destroy(manager: ProjectManager, Valid(form): Valid<DeleteProject>) -> laravel::Result<Redirect> {
    let project = manager.into_project();

    if form.confirm_name != project.name {
        invalid!(confirm_name => "Type the project name to delete the project.");
    }

    delete_project::start_delete(&project).await?;
    toast_success(format!("Project {} deleted.", project.name))?;

    Ok(redirect!(projects::index))
}
