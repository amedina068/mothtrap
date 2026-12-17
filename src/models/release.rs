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
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
