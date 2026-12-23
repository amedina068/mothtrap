//! The GitHub installation of a repository link. A call for a project uses it only when the
//! repository picker set the repository id, the installation belongs to the organization of the
//! project and is active, and the installation did not lose the repository.

use crate::models::{GithubApp, GithubInstallation, OrganizationId, Project, ProjectId, ProjectRepository};

/// A repository link that an active installation can read.
#[derive(Debug, Clone)]
pub struct LinkedRepository {
    pub link: ProjectRepository,
    /// The `github_repository_id` of the link.
    pub repository_id: i64,
    pub installation: GithubInstallation,
    pub app: GithubApp,
}

/// The GitHub id of the repository of the link, or `None` when the installation cannot read it. The
/// Integrations page uses the same rule, so a step that shows "Done" works.
pub fn readable_repository_id(
    link: &ProjectRepository,
    organization_id: OrganizationId,
    installation: &GithubInstallation,
    app: &GithubApp,
) -> Option<i64> {
    let readable = link.github_installation_id == Some(installation.id)
        && link.access_lost_at.is_none()
        && installation.organization_id == organization_id
        && installation.is_active()
        && installation.github_app_id == app.id
        && app.web_url == link.web_url;

    link.github_repository_id.filter(|_| readable)
}

/// The linked repository of the project, or `None`.
pub async fn for_project(project_id: ProjectId) -> laravel::Result<Option<LinkedRepository>> {
    let Some(link) = ProjectRepository::query()
        .filter(ProjectRepository::project_id.eq(project_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let Some(installation_id) = link.github_installation_id else {
        return Ok(None);
    };
    let Some(installation) = GithubInstallation::find(installation_id).await? else {
        return Ok(None);
    };
    let Some(project) = Project::find(project_id).await? else {
        return Ok(None);
    };
    let Some(app) = GithubApp::find(installation.github_app_id).await? else {
        return Ok(None);
    };
    let Some(repository_id) = readable_repository_id(&link, project.organization_id, &installation, &app) else {
        return Ok(None);
    };

    Ok(Some(LinkedRepository {
        link,
        repository_id,
        installation,
        app,
    }))
}
