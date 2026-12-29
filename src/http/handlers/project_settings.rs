//! The settings of a project: the name, the platform, the retention, the rate limit, the PII
//! rules, the teams that can open it, the hidden environments, the repository link and the delete.

use laravel::db::{self, col};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::delete_project;
use crate::actions::update_project::{self, Settings};
use crate::http::access::ProjectManager;
use crate::http::handlers::projects;
use crate::http::toast_success;
use crate::ingest::config::IngestConfig;
use crate::integrations::github::tokens::{self, Scope};
use crate::integrations::github::{client, linked};
use crate::models::{Deploy, GithubApp, GithubInstallation, OrganizationId, ProjectId};
use crate::queries;
use crate::services::code_links;
use crate::services::platforms::{self, Platform};
use crate::services::project_access::{self, ProjectMember};
use crate::services::project_settings;
use crate::support::utc;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSettings {
    #[validate(required, max_length(255), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: String,
    pub platform: Option<Platform>,
    #[validate(required, min_value(1), max_value(3650))]
    pub event_retention_days: i16,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Option<i32>,
    /// A form of an older page does not send the field. Then the stored limit stays.
    #[validate(min_value(1), max_value(1_000_000))]
    pub issue_limit_per_minute: Sometimes<Option<i32>>,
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
    /// A form of an older page does not send the field. Then the stored names stay.
    #[validate(
        max_items(50),
        each(
            required,
            max_length(64),
            regex(r"\A[A-Za-z0-9_.\-\[\]]+\z")
                .message("An allowed key can have letters, numbers, \"_\", \"-\", \".\", \"[\" and \"]\" only."),
        ),
    )]
    pub scrub_allow: Sometimes<Vec<String>>,
    /// A form of an older page does not send the field. Then the stored value stays.
    #[validate(required)]
    pub hide_emails: Sometimes<bool>,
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
    let environments = queries::environments::for_project(project.id).await?;
    let omitted_environments = environments.omitted;
    let environments: Vec<Value> = environments
        .rows
        .into_iter()
        .map(
            |environment| json!({ "id": environment.id, "name": environment.name, "is_hidden": environment.is_hidden }),
        )
        .collect();
    let scrub_rules = project_settings::words(project.scrub_rules.as_ref());
    let scrub_allow = project_settings::words(project.scrub_allow.as_ref());
    let manage = role >= project_access::MANAGE;
    let project_id = project.id;
    let organization_id = project.organization_id;
    let access = json!({
        "is_restricted": project.is_restricted,
        "teams": queries::teams::for_project(&project, manage).await?,
    });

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
                "issue_limit_per_minute": project.issue_limit_per_minute,
                "scrub_defaults": project.scrub_defaults,
                "scrub_rules": scrub_rules,
                "scrub_allow": scrub_allow,
                "hide_emails": project.hide_emails,
            }),
            platforms => platforms::options(),
            default_rate_limit => laravel::config().section::<IngestConfig>().page_rate_limit(),
            access,
            environments,
            omitted_environments,
            repository => inertia::defer(async move || repository(project_id).await).rescue(),
            github => inertia::defer(async move || github_repositories(organization_id, manage).await)
                .group("github")
                .rescue(),
            can => json!({ "update": manage, "delete": manage }),
        },
    ))
}

/// The repository link of the project and the preview of its code links. Both are null when the
/// project has no link. Each member can read it: it holds no secret.
async fn repository(project_id: ProjectId) -> laravel::Result<Value> {
    let Some(link) = code_links::link_for(project_id).await? else {
        return Ok(json!({ "link": null, "preview": null, "resolve": null }));
    };
    let preview = code_links::preview(&link).await?;
    let resolve = resolve_state(project_id).await?;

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
        "resolve": resolve,
    }))
}

/// The state of the two paths of resolve by commit: the last webhook of the GitHub App, and the
/// last deploy with a commit with the state of its scan. Null when the project has no link that
/// the GitHub App can read.
async fn resolve_state(project_id: ProjectId) -> laravel::Result<Value> {
    let Some(linked) = linked::for_project(project_id).await? else {
        return Ok(Value::Null);
    };
    let scan: Option<LastScan> = db::table("deploy_commit_scans")
        .select(["deploy_id", "status", "detail"])
        .filter(col("project_id").eq(project_id))
        .order_by(col("created_at").desc())
        .order_by(col("deploy_id").desc())
        .first()
        .await?;
    let deploy = match &scan {
        Some(scan) => Deploy::find(scan.deploy_id).await?,
        None => None,
    };

    Ok(json!({
        "webhook_active": linked.app.webhook_active,
        "last_webhook_at": utc::iso_opt(linked.app.last_webhook_at),
        "last_deploy_at": deploy.as_ref().map(|deploy| utc::iso(deploy.deployed_at)),
        "last_deploy_environment": deploy.as_ref().map(|deploy| deploy.environment.as_str()),
        "last_deploy_status": scan.as_ref().map(|scan| scan.status.as_str()),
        "last_deploy_detail": scan.as_ref().and_then(|scan| scan.detail.as_deref()),
    }))
}

/// The newest `deploy_commit_scans` row of a project.
#[derive(db::FromRow)]
struct LastScan {
    deploy_id: i64,
    status: String,
    detail: Option<String>,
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
    let issue_limit_per_minute = match form.issue_limit_per_minute {
        Sometimes::Present(limit) => limit,
        Sometimes::Missing => project.issue_limit_per_minute,
    };
    let scrub_allow = match form.scrub_allow {
        Sometimes::Present(names) => Some(names),
        Sometimes::Missing => None,
    };
    update_project::update_settings(
        &mut project,
        Settings {
            name: form.name,
            platform: form.platform.map(|platform| platform.as_str().to_owned()),
            event_retention_days: form.event_retention_days,
            rate_limit_per_minute: form.rate_limit_per_minute,
            issue_limit_per_minute,
            scrub_defaults: form.scrub_defaults,
            scrub_rules: form.scrub_rules,
            scrub_allow,
            hide_emails: form.hide_emails.present().copied(),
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
