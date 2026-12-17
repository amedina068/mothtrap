use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::ProjectId;

/// The ingest inserts a row for each new environment. The app owns `is_hidden`.
#[model]
pub struct Environment {
    pub id: i64,
    pub project_id: ProjectId,
    pub name: String,
    #[default]
    pub is_hidden: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
