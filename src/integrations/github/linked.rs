//! The GitHub installation of a repository link. A call for a project uses it only when the
//! repository picker set the repository id, the installation belongs to the organization of the
//! project and is active, and the installation did not lose the repository.

use crate::models::{GithubApp, GithubInstallation, Project, ProjectId, ProjectRepository};

/// A repository link that an active installation can read.
#[derive(Debug, Clone)]
pub struct LinkedRepository {
    pub link: ProjectRepository,
    /// The `github_repository_id` of the link.
    pub repository_id: i64,
    pub installation: GithubInstallation,
    pub app: GithubApp,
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
    let (Some(repository_id), Some(installation_id), None) = (
        link.github_repository_id,
        link.github_installation_id,
        link.access_lost_at,
    ) else {
        return Ok(None);
    };
    let Some(installation) = GithubInstallation::find(installation_id).await? else {
        return Ok(None);
    };
    let Some(project) = Project::find(project_id).await? else {
        return Ok(None);
    };

    if installation.organization_id != project.organization_id || !installation.is_active() {
        return Ok(None);
    }

    let Some(app) = GithubApp::find(installation.github_app_id).await? else {
        return Ok(None);
    };

    if app.web_url != link.web_url {
        return Ok(None);
    }

    Ok(Some(LinkedRepository {
        link,
        repository_id,
        installation,
        app,
    }))
}
