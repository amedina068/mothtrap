//! The repository link of a project: `PUT` saves it and `DELETE` removes it. An owner or an admin
//! of the organization can change it. The settings page shows it with a preview of the code links.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::project_repositories::{self, RepositoryLink};
use crate::http::access::ProjectManager;
use crate::http::toast_success;
use crate::integrations::github::{self, DEFAULT_WEB_URL};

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
}

/// `PUT /projects/{project}/repository`.
pub async fn update(manager: ProjectManager, Valid(form): Valid<UpdateRepository>) -> laravel::Result<Redirect> {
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
        },
    )
    .await?;

    toast_success("Repository link saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}/repository`.
pub async fn destroy(manager: ProjectManager) -> laravel::Result<Redirect> {
    project_repositories::remove(manager.project.id).await?;

    toast_success("Repository link removed.")?;

    Ok(Redirect::back())
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}
