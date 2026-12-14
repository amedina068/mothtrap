//! The one view-or-404 check of the project pages. A project or an issue of another organization
//! answers the same 404 as a record that does not exist, so the answer never shows that the record
//! exists. A member without the role for an action gets 403.

use laravel::prelude::*;

use crate::models::{Issue, OrganizationUser, Project, Role, User};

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

/// The project, when the user is a member of its organization. Else 404.
pub async fn project(user: &User, project_id: i64) -> laravel::Result<ProjectMember> {
    let project = Project::find(project_id).await?.or_abort(404)?;
    let role = role_in(user.id, project.organization_id).await?.or_abort(404)?;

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
