use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::ProjectId;

/// A deploy of protocol 1.2: a release went to an environment. The ingest worker inserts the rows.
/// `client_id` is the id of the item, unique in a project.
#[model]
pub struct Deploy {
    pub id: i64,
    pub project_id: ProjectId,
    pub release_id: i64,
    pub client_id: Uuid,
    pub environment: String,
    /// 7 to 40 lowercase hex characters.
    pub commit_sha: Option<String>,
    /// `owner/name`, as the SDK sent it.
    pub commit_repository: Option<String>,
    pub name: Option<String>,
    /// An `http://` or `https://` URL of the deploy tool.
    pub url: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// `finished_at`, else `started_at`, else the time when the server received the deploy.
    pub deployed_at: Timestamp,
    pub created_at: Option<Timestamp>,
}
