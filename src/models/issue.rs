use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{IssueId, IssueStatus, Level, ProjectId, UserId};

/// The ingest inserts issues and writes the level, the counters and the regression. The app writes
/// the state columns: `status`, `is_regression`, `resolved_at`, `resolved_in_release`,
/// `resolved_in_next_release`, `muted_until` and `assigned_user_id`.
#[model]
pub struct Issue {
    pub id: IssueId,
    pub project_id: ProjectId,
    pub fingerprint: String,
    pub secondary_hash: Option<String>,
    #[default]
    pub grouping_version: i16,
    pub title: String,
    pub culprit: Option<String>,
    pub level: Level,
    pub platform: Option<String>,
    #[default]
    pub status: IssueStatus,
    #[default]
    pub is_regression: bool,
    pub regressed_at: Option<Timestamp>,
    pub resolved_at: Option<Timestamp>,
    pub resolved_in_release: Option<String>,
    /// True when the user chose "Resolve in the next release". Then `resolved_in_release` is the
    /// latest release at the resolve, not the release that has the fix.
    #[default]
    pub resolved_in_next_release: bool,
    pub muted_until: Option<Timestamp>,
    pub assigned_user_id: Option<UserId>,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    #[default]
    pub times_seen: i64,
    /// The events of `times_seen` that have no row in `events`, because the issue was over its
    /// limit (`projects.issue_limit_per_minute`).
    #[default]
    pub times_sampled: i64,
    #[default]
    pub users_seen: i32,
    pub first_release: Option<String>,
    pub last_release: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The event count of an issue in one hour (UTC). The ingest upserts the rows.
///
/// The real primary key is `(issue_id, hour)`. The model key is `issue_id` only, so read these
/// rows with queries, and never update or delete one model.
#[model]
pub struct IssueHourlyCount {
    #[key]
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    pub hour: Timestamp,
    #[column("count")]
    pub events: i32,
}
