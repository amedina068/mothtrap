use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{IssueId, Level, ProjectId};

/// The ingest inserts events. The app deletes old events. `payload` is gzip-compressed JSON.
#[model]
pub struct Event {
    pub id: i64,
    pub project_id: ProjectId,
    pub issue_id: IssueId,
    pub event_id: Uuid,
    pub received_at: Timestamp,
    pub occurred_at: Option<Timestamp>,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub level: Level,
    pub platform: Option<String>,
    /// The id of a user of the monitored app, not of a Mothtrap user.
    pub user_id: Option<String>,
    #[serde(skip)]
    pub payload: Vec<u8>,
    pub payload_size: i32,
}

#[model]
pub struct EventTag {
    pub id: i64,
    pub event_id: i64,
    pub project_id: ProjectId,
    pub issue_id: IssueId,
    #[column("key")]
    pub tag_key: String,
    #[column("value")]
    pub tag_value: String,
}
