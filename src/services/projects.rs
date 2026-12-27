//! Finds and describes projects for the REST API, the MCP servers and the CLI, as
//! `App\Support\Instance\Projects` and `App\Support\ServerTokens` in the PHP app.
//!
//! The database holds only the digest of a server key. So `mothtrap.server_key` is null in each
//! list and show answer, and `mothtrap.server_key_hint` names the key. A create answer gives the
//! full key one time (`with_server_key`).
//!
//! The object `rustybar` has the same fields as `mothtrap`. It keeps the JSON of v0.4.0 working
//! until v1.0.0.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{
    Issue, IssueStatus, KeyKind, KeyScope, KeyValue, Organization, OrganizationId, Project, ProjectId, ProjectKey,
    User, UserId,
};
use crate::services::project_urls;
use crate::support::utc::iso8601;

/// A platform name, for example php, javascript or python.
pub fn is_platform_name(platform: &str) -> bool {
    let mut bytes = platform.bytes();

    matches!(bytes.next(), Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit())
        && platform.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-'))
}

/// The values that an SDK needs, as `Project::connectionDetails()`.
pub async fn connection(project: &Project) -> laravel::Result<Value> {
    let keys = ActiveKeys::of(&[project.id]).await?;

    Ok(connection_with(project, &keys))
}

/// The first active key of each project for each field of the connection: the Mothtrap server
/// key and the Mothtrap browser key.
struct ActiveKeys {
    server_key: HashMap<ProjectId, ProjectKey>,
    browser_key: HashMap<ProjectId, ProjectKey>,
}

impl ActiveKeys {
    /// Reads the active keys of the projects with one query.
    async fn of(project_ids: &[ProjectId]) -> laravel::Result<Self> {
        let mut keys = Self {
            server_key: HashMap::new(),
            browser_key: HashMap::new(),
        };

        if project_ids.is_empty() {
            return Ok(keys);
        }

        let rows = ProjectKey::query()
            .filter(ProjectKey::project_id.is_in(project_ids) & ProjectKey::is_active.eq(true))
            .order_by(ProjectKey::id.asc())
            .get()
            .await?;

        // The rows come oldest first, so the first key of each project wins.
        for key in rows {
            let map = match (key.kind, key.scope) {
                (KeyKind::Rustybar, Some(KeyScope::Server)) => &mut keys.server_key,
                (KeyKind::Rustybar, Some(KeyScope::Browser)) => &mut keys.browser_key,
                _ => continue,
            };
            map.entry(key.project_id).or_insert(key);
        }

        Ok(keys)
    }
}

fn connection_with(project: &Project, keys: &ActiveKeys) -> Value {
    let server_key = keys.server_key.get(&project.id);

    // The database holds only the digest of the server key, so the answer has its hint only.
    let mothtrap = json!({
        "url": project_urls::mothtrap(),
        "server_key": Value::Null,
        "server_key_hint": server_key.map(ProjectKey::visible_public_key),
        "browser_key": keys.browser_key.get(&project.id).map(|key| key.public_key.to_string()),
        "browser_key_allowed_origins": keys
            .browser_key
            .get(&project.id)
            .and_then(ProjectKey::allowed_origins_list)
            .unwrap_or_default(),
    });

    json!({
        "id": project.id,
        "name": project.name,
        "slug": project.slug,
        "mothtrap": mothtrap,
        "rustybar": mothtrap,
    })
}

/// The names of the objects with the URL and the keys: the name of v0.5.0 and the name of v0.4.0.
pub const CONNECTION_NAMES: [&str; 2] = ["mothtrap", "rustybar"];

/// Puts the full server key of a new project into the `mothtrap` and `rustybar` objects of a
/// `connection` or a `describe` value. Only a create answer calls it, because only a create has
/// the full key.
pub fn with_server_key(described: &mut Value, server_key: &KeyValue) {
    for name in CONNECTION_NAMES {
        if let Some(object) = described.get_mut(name) {
            object["server_key"] = json!(server_key.as_str());
        }
    }
}

/// The fields of a project that an agent needs, as `Projects::describe()`.
pub async fn describe(project: &Project) -> laravel::Result<Value> {
    let mut described = describe_many(std::slice::from_ref(project)).await?;

    Ok(described.pop().unwrap_or(Value::Null))
}

/// The issues of a project in numbers.
#[derive(db::FromRow)]
pub struct IssueTotals {
    project_id: ProjectId,
    pub unresolved: i64,
    /// The time of the newest event. The delete of old events does not change it.
    pub last_seen: Option<Timestamp>,
}

/// The totals of each project that has an issue. A deleted issue does not count.
pub async fn issue_totals(project_ids: &[ProjectId]) -> laravel::Result<HashMap<ProjectId, IssueTotals>> {
    if project_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let (unresolved, deleted) = (IssueStatus::Unresolved.as_str(), Issue::DELETED_STATUS);
    let project_ids = project_ids.to_vec();

    Ok(db::query!(
        "SELECT project_id, \
         SUM(CASE WHEN status = {unresolved} THEN 1 ELSE 0 END) AS unresolved, \
         MAX(last_seen) AS last_seen \
         FROM issues WHERE project_id IN ({...project_ids}) AND status <> {deleted} GROUP BY project_id"
    )
    .select_as::<IssueTotals>()
    .await?
    .into_iter()
    .map(|row| (row.project_id, row))
    .collect())
}

/// The fields of `describe` for each project, in the order of `projects`. It reads the keys, the
/// organizations and the issue totals of all the projects with 3 queries, not 5 for each project.
pub async fn describe_many(projects: &[Project]) -> laravel::Result<Vec<Value>> {
    let ids: Vec<ProjectId> = projects.iter().map(|project| project.id).collect();
    let keys = ActiveKeys::of(&ids).await?;
    let mut organization_ids: Vec<OrganizationId> = projects.iter().map(|project| project.organization_id).collect();
    organization_ids.sort_unstable();
    organization_ids.dedup();
    let organizations: HashMap<OrganizationId, Organization> = if organization_ids.is_empty() {
        HashMap::new()
    } else {
        Organization::query()
            .filter(Organization::id.is_in(organization_ids))
            .get()
            .await?
            .into_iter()
            .map(|organization| (organization.id, organization))
            .collect()
    };
    let totals = issue_totals(&ids).await?;

    Ok(projects
        .iter()
        .map(|project| {
            let mut description = connection_with(project, &keys);
            let totals = totals.get(&project.id);

            if let Value::Object(map) = &mut description {
                map.insert("platform".into(), json!(project.platform));
                map.insert(
                    "organization".into(),
                    organizations.get(&project.organization_id).map_or(Value::Null, |organization| {
                        json!({ "id": organization.id, "name": organization.name, "slug": organization.slug })
                    }),
                );
                map.insert(
                    "unresolved_issues".into(),
                    json!(totals.map_or(0, |totals| totals.unresolved)),
                );
                map.insert(
                    "last_seen".into(),
                    json!(totals.and_then(|totals| totals.last_seen).map(iso8601)),
                );
                map.insert("created_at".into(), json!(project.created_at.map(iso8601)));
            }

            description
        })
        .collect())
}

/// The Mothtrap keys of a project, oldest first. The CLI shows a browser key in full. The database
/// holds only the digest of a server key, so the CLI shows its hint.
pub async fn keys(project: &Project) -> laravel::Result<Vec<Value>> {
    let keys = crate::queries::project_keys::for_project(project.id).await?;

    Ok(keys
        .into_iter()
        .map(|key| {
            json!({
                "id": key.id,
                "name": key.name,
                "kind": key.kind,
                "public_key": key.visible_public_key(),
                "scope": key.scope,
                "is_active": key.is_active,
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

/// The live projects of the organizations where the user is a member now.
pub async fn of_user(user_id: UserId) -> laravel::Result<Vec<Project>> {
    Project::query()
        .filter(Project::organization_id.is_in(organization_ids(user_id).await?))
        .filter(Project::deleted_at.is_null())
        .order_by(Project::id)
        .get()
        .await
}

/// The ids of the organizations where the user is a member.
pub async fn organization_ids(user_id: UserId) -> laravel::Result<Vec<OrganizationId>> {
    db::table("organization_user")
        .filter(col("user_id").eq(user_id))
        .pluck::<OrganizationId>("organization_id")
        .await
}

pub(crate) async fn find_among(
    reference: &str,
    organizations: Option<Vec<OrganizationId>>,
) -> laravel::Result<Option<Project>> {
    Ok(matches_among(reference, organizations).await?.into_iter().next())
}

/// Each live project that the reference names, oldest first. An id and an
/// `organization-slug/project-slug` name one project at most. A slug names one project in each
/// organization that has it. A reference of digits is always an id.
pub(crate) async fn matches_among(
    reference: &str,
    organizations: Option<Vec<OrganizationId>>,
) -> laravel::Result<Vec<Project>> {
    let reference = reference.trim();
    let mut condition = Project::is_live();

    if let Some(organizations) = organizations {
        condition &= Project::organization_id.is_in(organizations);
    }

    if !reference.is_empty() && reference.bytes().all(|byte| byte.is_ascii_digit()) {
        let Ok(id) = reference.parse::<i64>() else {
            return Ok(Vec::new());
        };

        return Project::query()
            .filter(condition & Project::id.eq(ProjectId::new(id)))
            .get()
            .await;
    }

    if let Some((organization, slug)) = reference.split_once('/') {
        let Some(organization) = Organization::query()
            .filter(Organization::slug.eq(organization))
            .first()
            .await?
        else {
            return Ok(Vec::new());
        };

        condition &= Project::organization_id.eq(organization.id) & Project::slug.eq(slug);
    } else {
        condition &= Project::slug.eq(reference);
    }

    Project::query()
        .filter(condition)
        .order_by(Project::id.asc())
        .get()
        .await
}

/// An organization by id or slug. With no reference, the first organization of the first owner,
/// or else the first organization.
pub async fn organization(reference: Option<&str>) -> laravel::Result<Option<Organization>> {
    let reference = reference.unwrap_or("").trim();

    if !reference.is_empty() {
        if reference.bytes().all(|byte| byte.is_ascii_digit()) {
            return match reference.parse::<i64>() {
                Ok(id) => Organization::find(OrganizationId::new(id)).await,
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
    fn a_platform_name_has_lowercase_letters_digits_and_marks() {
        assert!(is_platform_name("php"));
        assert!(is_platform_name("javascript-react"));
        assert!(is_platform_name("node.js_2"));
        assert!(!is_platform_name("PHP"));
        assert!(!is_platform_name("-php"));
        assert!(!is_platform_name(&"a".repeat(33)));
        assert!(!is_platform_name(""));
    }
}
