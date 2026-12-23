//! How many projects of an organization have a repository from the GitHub App. It is the last step
//! of the GitHub setup on the Integrations page.

use std::collections::HashSet;

use serde::Serialize;

use crate::models::{OrganizationId, Project, ProjectId, ProjectRepository};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Progress {
    /// The projects of the organization.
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

/// A typed `owner/name` has no installation, so it does not count. A repository that the
/// installation lost does not count.
pub async fn progress(organization_id: OrganizationId) -> laravel::Result<Progress> {
    let projects = Project::query()
        .filter(Project::organization_id.eq(organization_id) & Project::is_live())
        .order_by(Project::id.asc())
        .get()
        .await?;
    let ids: Vec<ProjectId> = projects.iter().map(|project| project.id).collect();
    let linked: HashSet<ProjectId> = ProjectRepository::query()
        .filter(ProjectRepository::project_id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .filter(|link| link.github_installation_id.is_some() && link.access_lost_at.is_none())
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
