//! `/api/v1/projects`: list, show, create and update projects, and the health, the members and the
//! channels of a project.

use ingest_core::grouping::Version;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use super::{bad_cursor, data, json_with_status};
use crate::actions::create_project::create_project_with_keys;
use crate::actions::update_project::{self, SettingsPatch};
use crate::http::access::{ApiOrganizationManager, ApiProject, ApiProjectManager};
use crate::models::Project;
use crate::queries::{keyset_pages, project_overview};
use crate::services::api_tokens::ApiToken;
use crate::services::page;
use crate::services::platforms::Platform;
use crate::services::{project_settings, projects};
use crate::support::utc;

/// The query of a list: the page size and the cursor.
#[laravel::query]
pub struct PageQuery {
    pub per_page: Option<String>,
    pub cursor: Option<String>,
}

/// `GET /api/v1/projects`: the projects of each organization of the token user, by name, then id.
pub async fn index(token: ApiToken, Query(query): Query<PageQuery>) -> laravel::Result<Response> {
    let organizations = projects::organization_ids(token.user.id).await?;
    let page = keyset_pages::projects(
        organizations,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let data: Vec<Value> = page.items.iter().map(fields).collect();

    Ok(Json(page.into_page(data)).into_response())
}

/// `GET /api/v1/projects/{project}`: the project and the values that an SDK needs.
pub async fn show(ApiProject { member, .. }: ApiProject) -> laravel::Result<Response> {
    data(with_connection(&member.project).await?)
}

/// `GET /api/v1/projects/{project}/health`: why the project has no new events, or why an alert did
/// not arrive.
pub async fn health(ApiProject { member, .. }: ApiProject) -> laravel::Result<Response> {
    data(project_overview::health(member.project.id).await?)
}

/// `GET /api/v1/projects/{project}/members`: the members of its organization, with no email.
pub async fn members(ApiProject { member, .. }: ApiProject) -> laravel::Result<Response> {
    data(project_overview::members(member.project.organization_id).await?)
}

/// `GET /api/v1/projects/{project}/channels`: the channels of its organization, with no secret.
pub async fn channels(ApiProject { member, .. }: ApiProject) -> laravel::Result<Response> {
    data(project_overview::organization_channels(member.project.organization_id).await?)
}

/// The fields of a new project. The API does not require a platform. The route needs an API token,
/// and the `ApiOrganizationManager` argument of `store` checks `OrganizationPolicy::createProject`
/// before validation.
#[laravel::input]
#[validate(anyone)]
pub struct NewProject {
    #[validate(required, max_length(255), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: String,
    pub platform: Option<Platform>,
}

/// `POST /api/v1/projects`: a project in the current organization, with its keys.
pub async fn store(
    ApiOrganizationManager { membership, .. }: ApiOrganizationManager,
    Valid(input): Valid<NewProject>,
) -> laravel::Result<Response> {
    let platform = input.platform.map(Platform::as_str);
    let created = create_project_with_keys(&membership.organization, input.name.trim(), platform).await?;
    let mut body = with_connection(&created.project).await?;
    // The full server key shows only in this answer, one time.
    projects::with_server_key(&mut body["connection"], &created.server_key.value);

    Ok(json_with_status(StatusCode::CREATED, json!({ "data": body })))
}

/// The fields of an update. Each field is optional. The route needs an API token, and the
/// `ApiProjectManager` argument of `update` checks the access (404, then 403 for a member) before
/// validation.
#[laravel::input]
#[validate(anyone)]
pub struct ProjectChanges {
    #[validate(required, max_length(255), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: Sometimes<String>,
    pub platform: Sometimes<Option<Platform>>,
    #[validate(required, min_value(1), max_value(3650))]
    pub event_retention_days: Sometimes<i16>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Sometimes<Option<i32>>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub issue_limit_per_minute: Sometimes<Option<i32>>,
    #[validate(required)]
    pub hide_emails: Sometimes<bool>,
}

/// `PATCH /api/v1/projects/{project}`: changes only the fields of the request.
pub async fn update(
    ApiProjectManager(managed): ApiProjectManager,
    Valid(input): Valid<ProjectChanges>,
) -> laravel::Result<Response> {
    let mut project = managed.member.project;
    // The API stores no platform for an empty text. The settings page keeps the stored one.
    let patch = SettingsPatch {
        name: input.name.present().cloned(),
        platform: input
            .platform
            .present()
            .map(|platform| platform.map(|platform| platform.as_str().to_owned())),
        event_retention_days: input.event_retention_days.present().copied(),
        rate_limit_per_minute: input.rate_limit_per_minute.present().copied(),
        issue_limit_per_minute: input.issue_limit_per_minute.present().copied(),
        hide_emails: input.hide_emails.present().copied(),
        ..SettingsPatch::default()
    };

    update_project::patch_settings(&mut project, patch).await?;

    data(fields(&project))
}

/// The fields of a project in the API, as `ProjectController::project()`.
pub fn fields(project: &Project) -> Value {
    json!({
        "id": project.id,
        "organization_id": project.organization_id,
        "name": project.name,
        "slug": project.slug,
        "platform": project.platform,
        "event_retention_days": project.event_retention_days,
        "rate_limit_per_minute": project.rate_limit_per_minute,
        "issue_limit_per_minute": project.issue_limit_per_minute,
        "scrub_defaults": project.scrub_defaults,
        "scrub_rules": project_settings::words(project.scrub_rules.as_ref()),
        "scrub_allow": project_settings::words(project.scrub_allow.as_ref()),
        "hide_emails": project.hide_emails,
        // The rules of this server. A project cannot select them.
        "grouping_version": Version::CURRENT.number(),
        "created_at": utc::iso_opt(project.created_at),
    })
}

/// The fields and `connection`.
async fn with_connection(project: &Project) -> laravel::Result<Value> {
    let mut body = fields(project);
    body["connection"] = projects::connection(project).await?;

    Ok(body)
}
