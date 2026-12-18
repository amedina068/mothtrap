//! The repository link of a project: `PUT` saves it and `DELETE` removes it. An owner or an admin
//! of the organization can change it. The settings page shows it with a preview of the code links.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::project_repositories::{self, GithubRepository, RepositoryLink};
use crate::http::access::ProjectManager;
use crate::http::toast_success;
use crate::integrations::github::client;
use crate::integrations::github::tokens::{self, Scope};
use crate::integrations::github::{self, DEFAULT_WEB_URL};
use crate::jobs::expand_release_commit;
use crate::models::{GithubApp, GithubInstallation};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateRepository {
    #[validate(
        required,
        max_length(100),
        regex(r"\A[A-Za-z0-9_.\-]{1,100}\z")
            .message("The owner can have letters, numbers, \"_\", \"-\" and \".\" only."),
    )]
    pub owner: String,
    #[validate(
        required,
        max_length(100),
        regex(r"\A[A-Za-z0-9_.\-]{1,100}\z")
            .message("The repository name can have letters, numbers, \"_\", \"-\" and \".\" only."),
    )]
    pub name: String,
    /// The GitHub host. With no value, `https://github.com`.
    pub web_url: Option<String>,
    #[validate(required, max_length(255))]
    pub default_branch: String,
    #[validate(max_length(255))]
    pub source_root: Option<String>,
    #[validate(present, max_items(10), each(required, max_length(255)))]
    pub strip_prefixes: Vec<String>,
    /// The GitHub installation of the repository picker. With no value, the link has no
    /// installation.
    pub github_installation_id: Option<i64>,
    /// The GitHub id of the repository of the picker.
    pub github_repository_id: Option<i64>,
}

/// `PUT /projects/{project}/repository`.
pub async fn update(manager: ProjectManager, Valid(mut form): Valid<UpdateRepository>) -> laravel::Result<Redirect> {
    let picked = match (form.github_installation_id, form.github_repository_id) {
        (None, None) => None,
        (Some(installation_id), Some(repository_id)) => {
            let picked = picked_repository(&manager, installation_id, repository_id).await?;
            form.owner.clone_from(&picked.owner);
            form.name.clone_from(&picked.name);
            form.web_url = Some(picked.web_url.clone());

            Some(picked)
        }
        _ => invalid!(github_repository_id => "Pick a repository from the list."),
    };
    let web_url = form
        .web_url
        .as_deref()
        .map_or(DEFAULT_WEB_URL, |url| url.trim().trim_end_matches('/'))
        .to_owned();

    if !github::allowed_web_urls().await?.contains(&web_url) {
        invalid!(web_url => "Use https://github.com. Other GitHub hosts need a GitHub App.");
    }

    if matches!(form.owner.as_str(), "." | "..") {
        invalid!(owner => "The owner can have letters, numbers, \"_\", \"-\" and \".\" only.");
    }

    if matches!(form.name.as_str(), "." | "..") {
        invalid!(name => "The repository name can have letters, numbers, \"_\", \"-\" and \".\" only.");
    }

    if has_control(&form.default_branch) || form.default_branch.contains("..") {
        invalid!(default_branch => "The branch cannot have \"..\" or a control character.");
    }

    if let Some(root) = form.source_root.as_deref() {
        let parent = root.split(['/', '\\']).any(|segment| segment == "..");

        if has_control(root) || parent || root.contains("://") {
            invalid!(source_root => "The source root is a folder of the repository, for example apps/shop.");
        }
    }

    if let Some(index) = form.strip_prefixes.iter().position(|prefix| has_control(prefix)) {
        invalid!(format!("strip_prefixes.{index}") => "A prefix cannot have a control character.");
    }

    let project = manager.into_project();
    project_repositories::save(
        project.id,
        RepositoryLink {
            web_url,
            owner: form.owner,
            name: form.name,
            default_branch: form.default_branch.trim().to_owned(),
            source_root: form.source_root,
            strip_prefixes: form.strip_prefixes,
            github: picked.as_ref().map(|picked| GithubRepository {
                repository_id: picked.repository_id,
                installation_id: picked.installation_id,
            }),
        },
    )
    .await?;

    if picked.is_some() {
        expand_release_commit::queue_for_project(project.id).await?;
    }

    toast_success("Repository link saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}/repository`.
pub async fn destroy(manager: ProjectManager) -> laravel::Result<Redirect> {
    project_repositories::remove(manager.project.id).await?;

    toast_success("Repository link removed.")?;

    Ok(Redirect::back())
}

/// A repository of the picker after GitHub confirmed it.
struct Picked {
    repository_id: i64,
    installation_id: i64,
    web_url: String,
    owner: String,
    name: String,
}

/// Checks that the installation belongs to the organization of the project and is active, and
/// asks GitHub for the repository with a token for that repository only. GitHub gives the owner
/// and the name, so a typed name cannot point the link at another repository.
async fn picked_repository(
    manager: &ProjectManager,
    installation_id: i64,
    repository_id: i64,
) -> laravel::Result<Picked> {
    let installation = GithubInstallation::find(installation_id).await?.filter(|installation| {
        installation.organization_id == manager.project.organization_id && installation.is_active()
    });
    let Some(installation) = installation else {
        invalid!(github_repository_id => "Pick a repository of a GitHub installation of this organization.");
    };
    let Some(app) = GithubApp::find(installation.github_app_id).await? else {
        invalid!(github_repository_id => "Pick a repository of a GitHub installation of this organization.");
    };
    let repository = tokens::with_token(&app, &installation, &Scope::metadata_read(repository_id), |token| {
        let app = &app;

        async move { client::repository(app, &token, repository_id).await }
    })
    .await;

    match repository {
        Ok(repository) if repository.id == repository_id => Ok(Picked {
            repository_id,
            installation_id: installation.id,
            web_url: app.web_url.clone(),
            owner: repository.owner.login,
            name: repository.name,
        }),
        Ok(_) => invalid!(github_repository_id => "GitHub did not confirm the repository."),
        Err(error) => invalid!(github_repository_id => format!("GitHub did not confirm the repository. {error}")),
    }
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}
