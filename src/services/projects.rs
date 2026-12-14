//! Finds and describes projects for the REST API, the MCP servers and the CLI, as
//! `App\Support\Instance\Projects` and `App\Support\ServerTokens` in the PHP app.
//!
//! The Rollbar `post_server_item` token can write any event to the project, so only an owner or
//! an admin sees it, and an API token also needs `projects:write`. Other callers get the masked
//! value and `access_token_masked: true`. The CLI and the instance-admin server see it in full.

use laravel::db::{self, col};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{IssueStatus, KeyKind, KeyScope, Organization, Project, ProjectKey, Role, User};
use crate::services::api_tokens::{ApiToken, PROJECTS_WRITE, iso8601};
use crate::services::{project_access, project_urls};

/// A Sentry platform name, for example php, javascript or python.
pub fn is_platform_name(platform: &str) -> bool {
    let mut bytes = platform.bytes();

    matches!(bytes.next(), Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit())
        && platform.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-'))
}

/// True when the token user sees the server token of the project: an owner or an admin of its
/// organization, with a token that allows `projects:write`.
pub fn token_sees_server_token(role: Role, token: &ApiToken) -> bool {
    role >= project_access::MANAGE && token.allows(PROJECTS_WRITE)
}

/// The values that an SDK needs, as `Project::connectionDetails()`. With `masked = Some(...)` the
/// server token is masked when the flag is true, and `access_token_masked` says which.
pub async fn connection(project: &Project, masked: Option<bool>) -> laravel::Result<Value> {
    let sentry = active_key(project.id, KeyKind::Sentry, None).await?;
    let server = active_key(project.id, KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    let urls = project_urls::rollbar();
    let token = server.as_ref().map(|key| key.public_key.clone());

    let mut rollbar = json!({
        "endpoint": urls.endpoint,
        "item_url": urls.item_url,
        "access_token": token,
    });

    if let Some(masked) = masked {
        let hide = masked && server.is_some();

        if hide {
            rollbar["access_token"] = json!(server.as_ref().map(ProjectKey::visible_public_key));
        }

        rollbar["access_token_masked"] = json!(hide);
    }

    Ok(json!({
        "id": project.id,
        "name": project.name,
        "slug": project.slug,
        "dsn": sentry.map(|key| project_urls::dsn(&key.public_key, project.id)),
        "rollbar": rollbar,
    }))
}

async fn active_key(project_id: i64, kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<Option<ProjectKey>> {
    let mut condition =
        ProjectKey::project_id.eq(project_id) & ProjectKey::kind.eq(kind) & ProjectKey::is_active.eq(true);

    if let Some(scope) = scope {
        condition = condition & ProjectKey::scope.eq(scope);
    }

    ProjectKey::query()
        .filter(condition)
        .order_by(ProjectKey::id.asc())
        .first()
        .await
}

/// The fields of a project that an agent needs, as `Projects::describe()`. `masked` is as in
/// `connection`: `None` for the CLI and the instance-admin server.
pub async fn describe(project: &Project, masked: Option<bool>) -> laravel::Result<Value> {
    let mut description = connection(project, masked).await?;
    let organization = Organization::find(project.organization_id).await?;
    let unresolved = db::table("issues")
        .filter(col("project_id").eq(project.id))
        .filter(col("status").eq(IssueStatus::Unresolved))
        .count()
        .await?;
    let last_seen = db::table("issues")
        .filter(col("project_id").eq(project.id))
        .max::<Timestamp>("last_seen")
        .await?;

    if let Value::Object(map) = &mut description {
        map.insert("platform".into(), json!(project.platform));
        map.insert(
            "organization".into(),
            organization.map_or(
                Value::Null,
                |organization| json!({ "id": organization.id, "name": organization.name, "slug": organization.slug }),
            ),
        );
        map.insert("unresolved_issues".into(), json!(unresolved));
        map.insert("last_seen".into(), json!(last_seen.map(iso8601)));
        map.insert("created_at".into(), json!(project.created_at.map(iso8601)));
    }

    Ok(description)
}

/// The keys of a project, oldest first. A Sentry key has its DSN.
pub async fn keys(project: &Project) -> laravel::Result<Vec<Value>> {
    let keys = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .order_by(ProjectKey::id.asc())
        .get()
        .await?;

    Ok(keys
        .into_iter()
        .map(|key| {
            let dsn = (key.kind == KeyKind::Sentry).then(|| project_urls::dsn(&key.public_key, project.id));

            json!({
                "id": key.id,
                "name": key.name,
                "kind": key.kind,
                "public_key": key.public_key,
                "scope": key.scope,
                "is_active": key.is_active,
                "dsn": dsn,
                "rate_limit_per_minute": key.rate_limit_per_minute,
                "last_used_at": key.last_used_at.map(iso8601),
            })
        })
        .collect())
}

/// A project by id, by slug, or by `organization-slug/project-slug`. A slug that two
/// organizations use gives the oldest project. A project with a delete in progress is not found.
pub async fn find(reference: &str) -> laravel::Result<Option<Project>> {
    find_among(reference, None).await
}

/// Like `find`, among the projects of the organizations of the user.
pub async fn find_for_user(user: &User, reference: &str) -> laravel::Result<Option<Project>> {
    let organizations = organization_ids(user.id).await?;

    find_among(reference, Some(organizations)).await
}

/// The ids of the organizations where the user is a member.
pub async fn organization_ids(user_id: i64) -> laravel::Result<Vec<i64>> {
    db::table("organization_user")
        .filter(col("user_id").eq(user_id))
        .pluck::<i64>("organization_id")
        .await
}

async fn find_among(reference: &str, organizations: Option<Vec<i64>>) -> laravel::Result<Option<Project>> {
    let reference = reference.trim();
    let mut condition = Project::is_live();

    if let Some(organizations) = organizations {
        condition = condition & Project::organization_id.is_in(organizations);
    }

    if !reference.is_empty() && reference.bytes().all(|byte| byte.is_ascii_digit()) {
        let Ok(id) = reference.parse::<i64>() else {
            return Ok(None);
        };

        return Project::query().filter(condition & Project::id.eq(id)).first().await;
    }

    if let Some((organization, slug)) = reference.split_once('/') {
        let Some(organization) = Organization::query()
            .filter(Organization::slug.eq(organization))
            .first()
            .await?
        else {
            return Ok(None);
        };

        condition = condition & Project::organization_id.eq(organization.id) & Project::slug.eq(slug);
    } else {
        condition = condition & Project::slug.eq(reference);
    }

    Project::query()
        .filter(condition)
        .order_by(Project::id.asc())
        .first()
        .await
}

/// An organization by id or slug. With no reference, the first organization of the first owner,
/// or else the first organization.
pub async fn organization(reference: Option<&str>) -> laravel::Result<Option<Organization>> {
    let reference = reference.unwrap_or("").trim();

    if !reference.is_empty() {
        if reference.bytes().all(|byte| byte.is_ascii_digit()) {
            return match reference.parse::<i64>() {
                Ok(id) => Organization::find(id).await,
                Err(_) => Ok(None),
            };
        }

        return Organization::query()
            .filter(Organization::slug.eq(reference))
            .first()
            .await;
    }

    let owner = User::query()
        .filter(User::is_owner.eq(true))
        .order_by(User::id.asc())
        .first()
        .await?;

    if let Some(owner) = owner {
        let ids = organization_ids(owner.id).await?;

        if let Some(organization) = Organization::query()
            .filter(Organization::id.is_in(ids))
            .order_by(Organization::id.asc())
            .first()
            .await?
        {
            return Ok(Some(organization));
        }
    }

    Organization::query().order_by(Organization::id.asc()).first().await
}

#[cfg(test)]
mod tests {
    use super::is_platform_name;

    #[test]
    fn a_platform_name_is_a_sentry_name() {
        assert!(is_platform_name("php"));
        assert!(is_platform_name("javascript-react"));
        assert!(is_platform_name("node.js_2"));
        assert!(!is_platform_name("PHP"));
        assert!(!is_platform_name("-php"));
        assert!(!is_platform_name(&"a".repeat(33)));
        assert!(!is_platform_name(""));
    }
}
