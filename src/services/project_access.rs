//! The one view-or-404 check of a project, for the web routes, the REST API and the MCP tools.
//!
//! A project or an issue of another organization answers the same 404 as a record that does not
//! exist, so the answer never shows that the record exists. A deleted project also answers 404. A
//! member without the role for an action gets 403.
//!
//! The web routes do not call these functions themselves: a handler takes an extractor of
//! `http::access` (`ProjectMember`, `ProjectManager` or `ProjectIssue`), and the extractor calls
//! [`view`] and [`issue`].
//!
//! The role comes from the organization of the project, not from the current organization: a
//! user in two organizations can open the projects of both.

use laravel::prelude::*;

use crate::models::{Issue, IssueId, Organization, OrganizationId, OrganizationUser, Project, Role, User, UserId};
use crate::services::projects;

/// The role that `ProjectPolicy::update`, `delete`, `manageKeys` and `manageAlerts` need.
pub const MANAGE: Role = Role::Admin;

/// A project that the user can see, and the role of the user in its organization.
#[derive(Debug, Clone)]
pub struct ProjectMember {
    pub project: Project,
    pub role: Role,
}

impl ProjectMember {
    /// Each member of the organization can change the state of an issue and comment on it.
    pub fn can_update_issues(&self) -> bool {
        self.role >= Role::Member
    }
}

/// The issue of the project. A deleted issue and an issue of another project are 404.
pub async fn issue(project: &Project, issue_id: IssueId) -> laravel::Result<Issue> {
    Issue::query()
        .filter(Issue::id.eq(issue_id) & Issue::project_id.eq(project.id) & Issue::is_live())
        .first()
        .await?
        .or_abort(404)
}

/// The role of the user in the organization of the project, or `None` for a user who is not a
/// member. `OrganizationUser::role_of` is the one query of a role.
pub async fn role_in(user_id: UserId, project: &Project) -> laravel::Result<Option<Role>> {
    OrganizationUser::role_of(project.organization_id, user_id).await
}

/// The role of the user in the organization of the project. Answers 404 when the user is not a
/// member, or when a delete has started on the project.
pub async fn view(user: &User, project: &Project) -> laravel::Result<Role> {
    if project.deleted_at.is_some() {
        laravel::abort!(404);
    }

    role_in(user.id, project).await?.or_abort(404)
}

/// The issue, its project and the role of the user, when the user can see the project. `None` for
/// an issue that does not exist, a deleted issue, an issue of another organization and an issue of a
/// deleted project, so the caller answers each case the same way.
pub async fn find_issue(user: &User, issue_id: IssueId) -> laravel::Result<Option<(Issue, Project, Role)>> {
    let Some(issue) = Issue::find_live(issue_id).await? else {
        return Ok(None);
    };
    let Some(project) = Project::find(issue.project_id).await? else {
        return Ok(None);
    };
    if project.deleted_at.is_some() {
        return Ok(None);
    }

    Ok(role_in(user.id, &project).await?.map(|role| (issue, project, role)))
}

/// A project of the organizations of the user, by id, by slug, or by
/// `organization-slug/project-slug`, as `projects::find`. A project of another organization and a
/// deleted project are `None`. The MCP tools find a project with it.
pub async fn find_by_reference(user: &User, reference: &str) -> laravel::Result<Option<Project>> {
    let organizations = projects::organization_ids(user.id).await?;

    projects::find_among(reference, Some(organizations)).await
}

/// The project of an `/api/v1/projects/{project}` path and the role of the user. The reference is
/// an id, a slug or `organization-slug/project-slug`, as `find_by_reference`. A reference of
/// digits is always an id. A project of another organization, a deleted project and a missing
/// project answer 404. A slug that two or more organizations of the user have answers 409, and the
/// message lists each `organization-slug/project-slug`.
pub async fn find_in_path(user: &User, reference: &str) -> laravel::Result<(Project, Role)> {
    let organizations = projects::organization_ids(user.id).await?;
    let mut matches = projects::matches_among(reference, Some(organizations)).await?;

    if matches.len() > 1 {
        return Err(ambiguous_slug(reference.trim(), &matches).await?);
    }

    let project = matches.pop().or_abort(404)?;
    let role = view(user, &project).await?;

    Ok((project, role))
}

/// The 409 of a slug that two or more organizations of the user have.
async fn ambiguous_slug(slug: &str, matches: &[Project]) -> laravel::Result<laravel::Error> {
    let ids: Vec<OrganizationId> = matches.iter().map(|project| project.organization_id).collect();
    let mut choices: Vec<String> = Organization::query()
        .filter(Organization::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|organization| format!("{}/{slug}", organization.slug))
        .collect();
    choices.sort();

    Ok(laravel::abort_with(
        StatusCode::CONFLICT,
        format!(
            "The project slug `{slug}` is in more than one of your organizations. Use one of: {}.",
            choices.join(", ")
        ),
    ))
}
