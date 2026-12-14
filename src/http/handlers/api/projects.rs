//! `/api/v1/projects`: list, show, create and update projects.

use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidatesRequest};
use serde_json::{Value, json};

use super::{bad_cursor, data, forbidden, json_with_status};
use crate::actions::create_project::create_project;
use crate::models::Project;
use crate::services::api_tokens::ApiToken;
use crate::services::page::{self, CursorValue, Keyset, Order};
use crate::services::{current_organization, project_access, projects};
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
    let builder = laravel::db::table("projects")
        .select(["projects.*"])
        .filter(laravel::db::col("projects.organization_id").is_in(organizations))
        .filter(laravel::db::col("projects.deleted_at").is_null());
    let keyset = Keyset::new([
        Order::text("projects.name", "name", false),
        Order::integer("projects.id", "id", false),
    ]);
    let page = keyset
        .paginate::<Project>(
            builder,
            page::per_page(query.per_page.as_deref()),
            query.cursor.as_deref(),
            |project| {
                vec![
                    CursorValue::Text(project.name.clone()),
                    CursorValue::Integer(project.id),
                ]
            },
        )
        .await?
        .map_err(|_| bad_cursor())?;
    let data: Vec<Value> = page.items.iter().map(fields).collect();

    Ok(Json(page.into_page(data)).into_response())
}

/// `GET /api/v1/projects/{project}`: the project and the values that an SDK needs.
pub async fn show(token: ApiToken, Params(project_id): Params<u64>) -> laravel::Result<Response> {
    let (project, role) = super::project(&token, project_id).await?;

    data(with_connection(&project, role, &token).await?)
}

/// The fields of a new project. The API does not require a platform.
#[laravel::input]
pub struct NewProject {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(one_of("laravel", "php", "javascript", "vue", "react", "node", "python", "other"))]
    pub platform: Option<String>,
}

impl ValidatesRequest for NewProject {
    /// `OrganizationPolicy::createProject` on the current organization: 404 with no organization,
    /// 403 for a member.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let token = request.extension::<ApiToken>().or_abort(401)?;
        let membership = current_organization::for_user_or_fail(&token.user).await?;

        if !membership.has_role(project_access::MANAGE) {
            return Err(forbidden());
        }

        Ok(true)
    }
}

/// `POST /api/v1/projects`: a project in the current organization, with its keys.
pub async fn store(token: ApiToken, Valid(input): Valid<NewProject>) -> laravel::Result<Response> {
    let membership = current_organization::for_user_or_fail(&token.user).await?;
    let platform = input.platform.as_deref().filter(|platform| !platform.is_empty());
    let project = create_project(&membership.organization, input.name.trim(), platform).await?;
    let body = with_connection(&project, membership.role, &token).await?;

    Ok(json_with_status(201, json!({ "data": body })))
}

/// The fields of an update. Each field is optional.
#[laravel::input]
pub struct ProjectChanges {
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
    #[validate(one_of("laravel", "php", "javascript", "vue", "react", "node", "python", "other"))]
    pub platform: Sometimes<Option<String>>,
    #[validate(required, min_value(1), max_value(3650))]
    pub event_retention_days: Sometimes<i16>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Sometimes<Option<i32>>,
}

impl ValidatesRequest for ProjectChanges {
    /// 404 for a project that the user cannot see, then `ProjectPolicy::update`: 403 for a member.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let token = request.extension::<ApiToken>().or_abort(401)?;
        let project_id = request
            .route("project")
            .and_then(|id| id.parse::<u64>().ok())
            .or_abort(404)?;
        let (_, role) = super::project(token, project_id).await?;

        if role < project_access::MANAGE {
            return Err(forbidden());
        }

        Ok(true)
    }
}

/// `PATCH /api/v1/projects/{project}`: changes only the fields of the request.
pub async fn update(
    token: ApiToken,
    Params(project_id): Params<u64>,
    Valid(input): Valid<ProjectChanges>,
) -> laravel::Result<Response> {
    let (mut project, _) = super::project(&token, project_id).await?;
    let name = input
        .name
        .present()
        .map_or_else(|| project.name.clone(), |name| name.trim().to_owned());
    let platform = match input.platform.present() {
        Some(platform) => platform.clone().filter(|platform| !platform.is_empty()),
        None => project.platform.clone(),
    };
    let retention = input
        .event_retention_days
        .present()
        .copied()
        .unwrap_or(project.event_retention_days);
    let rate_limit = match input.rate_limit_per_minute.present() {
        Some(limit) => *limit,
        None => project.rate_limit_per_minute,
    };

    update!(project {
        name: name,
        platform: platform,
        event_retention_days: retention,
        rate_limit_per_minute: rate_limit,
    })
    .await?;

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
        "grouping_version": project.grouping_version,
        "created_at": utc::iso_opt(project.created_at),
    })
}

/// The fields and `connection`. The server token is masked unless the token user may see it.
async fn with_connection(project: &Project, role: crate::models::Role, token: &ApiToken) -> laravel::Result<Value> {
    let masked = !projects::token_sees_server_token(role, token);
    let mut body = fields(project);
    body["connection"] = projects::connection(project, Some(masked)).await?;

    Ok(body)
}
