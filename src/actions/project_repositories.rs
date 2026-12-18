//! The writes of the repository link of a project. A project has at most one link, so a save
//! replaces the link.

use laravel::db::Json;
use laravel::model::{create, update};

use crate::models::{ProjectId, ProjectRepository};

/// The validated input of a repository link.
#[derive(Debug, Clone)]
pub struct RepositoryLink {
    pub web_url: String,
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    pub source_root: Option<String>,
    pub strip_prefixes: Vec<String>,
}

/// Saves the link of the project. The source root loses its slashes at the start and at the end,
/// and an empty prefix goes.
pub async fn save(project_id: ProjectId, link: RepositoryLink) -> laravel::Result<ProjectRepository> {
    let source_root = link
        .source_root
        .as_deref()
        .map(|root| root.trim().trim_matches('/'))
        .filter(|root| !root.is_empty())
        .map(str::to_owned);
    let strip_prefixes: Vec<String> = link
        .strip_prefixes
        .iter()
        .map(|prefix| prefix.trim().to_owned())
        .filter(|prefix| !prefix.is_empty())
        .collect();
    let existing = ProjectRepository::query()
        .filter(ProjectRepository::project_id.eq(project_id))
        .first()
        .await?;

    match existing {
        Some(mut repository) => {
            update!(repository {
                web_url: link.web_url,
                owner: link.owner,
                name: link.name,
                default_branch: link.default_branch,
                source_root,
                strip_prefixes: Json(strip_prefixes),
            })
            .await?;

            Ok(repository)
        }
        None => {
            create!(ProjectRepository {
                project_id,
                provider: "github",
                web_url: link.web_url,
                owner: link.owner,
                name: link.name,
                default_branch: link.default_branch,
                source_root,
                strip_prefixes: Json(strip_prefixes),
            })
            .await
        }
    }
}

/// Removes the link of the project. The frames of the project lose their code links.
pub async fn remove(project_id: ProjectId) -> laravel::Result<u64> {
    ProjectRepository::query()
        .filter(ProjectRepository::project_id.eq(project_id))
        .delete()
        .await
}
