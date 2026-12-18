use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::ProjectId;

/// The repository link of a project. The code links of the stack frames read it. A project has at
/// most one link.
#[model]
pub struct ProjectRepository {
    pub id: i64,
    pub project_id: ProjectId,
    /// `github`. The column keeps the option of another host type open.
    #[default]
    pub provider: String,
    /// The web address of the GitHub host, for example `https://github.com`.
    #[default]
    pub web_url: String,
    pub owner: String,
    pub name: String,
    #[default]
    pub default_branch: String,
    /// The folder of the app in a monorepo, for example `apps/shop`.
    pub source_root: Option<String>,
    /// The path prefixes that the code links remove from `abs_path`. A `*` matches one segment.
    #[default]
    pub strip_prefixes: Json<Vec<String>>,
    /// The id of the repository on GitHub. The repository picker sets it. A rename keeps it.
    pub github_repository_id: Option<i64>,
    /// The GitHub installation that can read the repository.
    pub github_installation_id: Option<i64>,
    /// When the installation lost the repository, from the `installation_repositories` webhook.
    pub access_lost_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
