use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{Level, ProjectId, UserId};

/// A group that a person deleted and discarded. The ingest counts the next events of the group in
/// `events` and `last_event_at`, and does not store them.
#[model]
pub struct DiscardedGroup {
    pub id: i64,
    pub project_id: ProjectId,
    pub fingerprint: String,
    pub secondary_hash: Option<String>,
    #[default]
    pub grouping_version: i16,
    pub title: String,
    pub culprit: Option<String>,
    pub level: Level,
    pub platform: Option<String>,
    pub discarded_by_user_id: Option<UserId>,
    #[default]
    pub events: i64,
    pub last_event_at: Option<Timestamp>,
    pub created_at: Timestamp,
}
