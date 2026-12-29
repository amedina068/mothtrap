//! How many projects of an organization have a repository from the GitHub App. It is the last step
//! of the GitHub setup on the Integrations page.

use std::collections::HashSet;

use serde::Serialize;

use crate::integrations::github::linked;
use crate::models::{GithubApp, GithubInstallation, OrganizationId, Project, ProjectId, ProjectRepository, UserId};
use crate::services::project_access;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Progress {
    /// The projects of the organization that the viewer can open.
    pub total: usize,
    /// The projects with a picked repository that the GitHub App can read.
    pub linked: usize,
    /// The first project with no such repository.
    pub next: Option<NextProject>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NextProject {
    pub id: ProjectId,
    pub name: String,
}

/// Counts the links that `linked::for_project` accepts. `installations` are the rows of the
/// organization and `apps` are all the apps, so the number of queries does not depend on the number
/// of projects.
pub async fn progress(
    organization_id: OrganizationId,
    viewer: UserId,
    installations: &[GithubInstallation],
    apps: &[GithubApp],
) -> laravel::Result<Progress> {
    let projects = Project::query()
        .filter(Project::organization_id.eq(organization_id) & Project::is_live() & project_access::visible_to(viewer))
        .order_by(Project::id.asc())
        .get()
        .await?;
    let ids: Vec<ProjectId> = projects.iter().map(|project| project.id).collect();
    let linked: HashSet<ProjectId> = ProjectRepository::query()
        .filter(ProjectRepository::project_id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .filter(|link| {
            installations.iter().any(|installation| {
                apps.iter()
                    .any(|app| linked::readable_repository_id(link, organization_id, installation, app).is_some())
            })
        })
        .map(|link| link.project_id)
        .collect();

    Ok(Progress {
        total: projects.len(),
        linked: linked.len(),
        next: projects
            .into_iter()
            .find(|project| !linked.contains(&project.id))
            .map(|project| NextProject {
                id: project.id,
                name: project.name,
            }),
    })
}
