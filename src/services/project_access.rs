//! The one view-or-404 check of a project, for the web routes, the REST API and the MCP tools.
//!
//! A project or an issue of another organization answers the same 404 as a record that does not
//! exist, so the answer never shows that the record exists. A deleted project and a restricted
//! project of another team also answer 404. A member without the role for an action gets 403.
//!
//! [`opens`] is the one definition of who can open a project. [`visible_to`] uses it for a list of
//! projects, and [`can_open`] uses it for a list of users. Do not read the projects of an
//! organization for a user without [`visible_to`].
//!
//! The web routes do not call these functions themselves: a handler takes an extractor of
//! `http::access` (`ProjectMember`, `ProjectManager` or `ProjectIssue`), and the extractor calls
//! [`view`] and [`issue`].
//!
//! The role comes from the organization of the project, not from the current organization: a
//! user in two organizations can open the projects of both.

use laravel::db::{self, Builder, Condition, col};
use laravel::prelude::*;

use crate::models::{Issue, IssueId, Organization, OrganizationId, Project, ProjectId, Role, User, UserId};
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

/// The projects that the user can open, as a filter for a query of `projects`. A deleted project
/// can be among them, so add `Project::is_live()`.
pub fn visible_to(user_id: UserId) -> Condition {
    db::exists(
        db::table("organization_user")
            .filter(col("organization_user.organization_id").eq(col("projects.organization_id")))
            .filter(col("organization_user.user_id").eq(user_id))
            .filter(opens()),
    )
}

/// The users who can open the project, as a filter for a query of `users`.
pub fn can_open(project_id: ProjectId) -> Condition {
    db::exists(memberships_of(project_id).filter(col("organization_user.user_id").eq(col("users.id"))))
}

/// Each pair of a member of the organization and a project of the organization that the member cannot
/// open.
pub(crate) async fn closed_projects(organization_id: OrganizationId) -> laravel::Result<Vec<(UserId, ProjectId)>> {
    let rows: Vec<ClosedProject> = db::table("organization_user")
        .join(
            "projects",
            col("projects.organization_id").eq(col("organization_user.organization_id")),
        )
        .select(["organization_user.user_id", "projects.id AS project_id"])
        .filter(col("organization_user.organization_id").eq(organization_id))
        .filter(!opens())
        .get()
        .await?;

    Ok(rows.into_iter().map(|row| (row.user_id, row.project_id)).collect())
}

#[derive(db::FromRow)]
struct ClosedProject {
    user_id: UserId,
    project_id: ProjectId,
}

/// Whether a member (a row of `organization_user`) can open a project of the organization (a row of
/// `projects`): an admin or an owner opens each project, each member opens a project that is not
/// restricted, and a member of one of its teams opens a restricted project.
fn opens() -> Condition {
    col("organization_user.role").is_in([Role::Admin, Role::Owner])
        | col("projects.is_restricted").eq(false)
        | db::exists(
            db::table("project_team")
                .join("team_user", col("team_user.team_id").eq(col("project_team.team_id")))
                .filter(col("project_team.project_id").eq(col("projects.id")))
                .filter(col("team_user.user_id").eq(col("organization_user.user_id"))),
        )
}

/// The issue of the project. A deleted issue and an issue of another project are 404.
pub async fn issue(project: &Project, issue_id: IssueId) -> laravel::Result<Issue> {
    Issue::query()
        .filter(Issue::id.eq(issue_id) & Issue::project_id.eq(project.id) & Issue::is_live())
        .first()
        .await?
        .or_abort(404)
}

/// The role of the user in the organization of the project, or `None` for a user who cannot open
/// the project.
pub async fn role_in(user_id: UserId, project: &Project) -> laravel::Result<Option<Role>> {
    memberships_of(project.id)
        .filter(col("organization_user.user_id").eq(user_id))
        .value::<Role>("organization_user.role")
        .await
}

/// The rows of `organization_user` of the members who can open the project.
fn memberships_of(project_id: ProjectId) -> Builder {
    db::table("organization_user")
        .join(
            "projects",
            col("projects.organization_id").eq(col("organization_user.organization_id")),
        )
        .filter(col("projects.id").eq(project_id))
        .filter(opens())
}

/// The role of the user in the organization of the project. Answers 404 when the user cannot open
/// the project, or when a delete has started on it.
pub async fn view(user: &User, project: &Project) -> laravel::Result<Role> {
    if project.deleted_at.is_some() {
        laravel::abort!(404);
    }

    role_in(user.id, project).await?.or_abort(404)
}

/// The issue, its project and the role of the user, when the user can see the project. `None` for
/// an issue that does not exist, a deleted issue, an issue of a project that the user cannot open and
/// an issue of a deleted project, so the caller answers each case the same way.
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

/// The project that a reference names.
#[derive(Debug, Clone)]
pub enum Found {
    One(Box<Project>),
    /// No project, a deleted project, or a project that the user cannot open.
    None,
    /// A slug of more than one organization. Each choice is an `organization-slug/project-slug`.
    Many(Vec<String>),
}

/// A project that the user can open, by id, by slug, or by
/// `organization-slug/project-slug`. The product MCP tools find a project with it.
pub async fn find_by_reference(user: &User, reference: &str) -> laravel::Result<Found> {
    find_among(reference, Some(user.id)).await
}

/// A project of the instance, for the instance-admin MCP tools.
pub async fn find_in_instance(reference: &str) -> laravel::Result<Found> {
    find_among(reference, None).await
}

async fn find_among(reference: &str, viewer: Option<UserId>) -> laravel::Result<Found> {
    let mut matches = projects::matches_among(reference, viewer).await?;

    if matches.len() > 1 {
        return Ok(Found::Many(choices(reference.trim(), &matches).await?));
    }

    Ok(matches
        .pop()
        .map_or(Found::None, |project| Found::One(Box::new(project))))
}

/// The project of an `/api/v1/projects/{project}` path and the role of the user. The reference is
/// an id, a slug or `organization-slug/project-slug`, as `find_by_reference`. A reference of
/// digits is always an id. A project that the user cannot open, a deleted project and a missing
/// project answer 404. A slug that two or more organizations of the user have answers 409, and the
/// message lists each `organization-slug/project-slug`.
pub async fn find_in_path(user: &User, reference: &str) -> laravel::Result<(Project, Role)> {
    let project = match find_by_reference(user, reference).await? {
        Found::One(project) => *project,
        Found::None => return Err(laravel::abort(404)),
        Found::Many(choices) => {
            return Err(laravel::abort_with(
                StatusCode::CONFLICT,
                ambiguous_message(reference, &choices),
            ));
        }
    };
    let role = view(user, &project).await?;

    Ok((project, role))
}

/// The text of the error for a slug that two or more organizations of the user have.
pub fn ambiguous_message(reference: &str, choices: &[String]) -> String {
    format!(
        "The project slug `{}` is in more than one of your organizations. Use one of: {}.",
        reference.trim(),
        choices.join(", ")
    )
}

/// The `organization-slug/project-slug` of each match, in the order of the text.
async fn choices(slug: &str, matches: &[Project]) -> laravel::Result<Vec<String>> {
    let ids: Vec<OrganizationId> = matches.iter().map(|project| project.organization_id).collect();
    let mut choices: Vec<String> = Organization::query()
        .filter(Organization::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|organization| format!("{}/{slug}", organization.slug))
        .collect();
    choices.sort();

    Ok(choices)
}
