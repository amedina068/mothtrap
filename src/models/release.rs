use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::ProjectId;

/// The ingest inserts a row for each new version. The app owns `released_at`.
#[model]
pub struct Release {
    pub id: i64,
    pub project_id: ProjectId,
    pub version: String,
    pub released_at: Option<Timestamp>,
    /// The commit of the release: 7 to 40 lowercase hex characters.
    pub commit_sha: Option<String>,
    /// Where `commit_sha` came from: `deploy` or `release_name`.
    pub commit_source: Option<String>,
    /// The `owner/name` of the repository that the deploy named.
    pub commit_repository: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
