//! The one view-or-404 check of the project pages, as `AuthorizesProjects` in the PHP app.
//!
//! A project or an issue of another organization answers the same 404 as a record that does not
//! exist, so the answer never shows that the record exists. A deleted project also answers 404. A
//! member without the role for an action gets 403.
//!
//! The role comes from the organization of the project, not from the current organization: a
//! user in two organizations can open the projects of both.

use laravel::prelude::*;

use crate::models::{Issue, OrganizationUser, Project, Role, User};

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

/// The project, when the user is a member of its organization and no delete has started on it.
/// Else 404.
pub async fn project(user: &User, project_id: i64) -> laravel::Result<ProjectMember> {
    let (project, role) = find(user, project_id).await?;

    Ok(ProjectMember { project, role })
}

/// The issue of the project. An issue of another project is 404.
pub async fn issue(project: &Project, issue_id: i64) -> laravel::Result<Issue> {
    Issue::query()
        .filter(Issue::id.eq(issue_id) & Issue::project_id.eq(project.id))
        .first()
        .await?
        .or_abort(404)
}

/// The role of the user in the organization, or `None` for a user who is not a member.
pub async fn role_in(user_id: i64, organization_id: i64) -> laravel::Result<Option<Role>> {
    let membership = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(user_id) & OrganizationUser::organization_id.eq(organization_id))
        .first()
        .await?;

    Ok(membership.map(|membership| membership.role))
}

/// The role of the user in the organization of the project. Answers 404 when the user is not a
/// member, or when a delete has started on the project.
pub async fn view(user: &User, project: &Project) -> laravel::Result<Role> {
    if project.deleted_at.is_some() {
        laravel::abort!(404);
    }

    role_in(user.id, project.organization_id).await?.or_abort(404)
}

/// Like `view`, then answers 403 when the role is lower than `minimum`.
pub async fn require(user: &User, project: &Project, minimum: Role) -> laravel::Result<Role> {
    let role = view(user, project).await?;

    if role < minimum {
        laravel::abort!(403);
    }

    Ok(role)
}

/// The `authorize` hook of a form on a project route: answers 404 or 403 before the input is
/// validated, as the PHP controllers check the project first.
pub async fn authorize_request(request: &Request, minimum: Role) -> laravel::Result<bool> {
    let user: User = request.user().await?.or_abort(404)?;
    let project: Project = request.model("project").await?;

    require(&user, &project, minimum).await?;

    Ok(true)
}

/// The issue, its project and the role of the user, when the user can see the project. `None` for
/// an issue that does not exist, an issue of another organization and an issue of a deleted
/// project, so the caller answers each case the same way.
pub async fn find_issue(user: &User, issue_id: i64) -> laravel::Result<Option<(Issue, Project, Role)>> {
    let Some(issue) = Issue::find(issue_id).await? else {
        return Ok(None);
    };
    let Some(project) = Project::find(issue.project_id).await? else {
        return Ok(None);
    };
    if project.deleted_at.is_some() {
        return Ok(None);
    }

    Ok(role_in(user.id, project.organization_id)
        .await?
        .map(|role| (issue, project, role)))
}

/// Finds a project by the id of the URL and checks that the user can view it.
pub async fn find(user: &User, project_id: i64) -> laravel::Result<(Project, Role)> {
    let project = Project::find(project_id).await?.or_abort(404)?;
    let role = view(user, &project).await?;

    Ok((project, role))
}
