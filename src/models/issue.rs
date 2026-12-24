use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{IssueId, IssueStatus, Level, MuteCondition, ProjectId, UserId};

/// The ingest inserts issues and writes the level, the counters and the regression. The app writes
/// the state columns: `status`, `is_regression`, `resolved_at`, `resolved_in_release`,
/// `resolved_in_next_release`, the mute columns, `assigned_user_id` and `deleted_at`.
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
    /// The count that ends the mute. Null for a mute with a time or with no end.
    pub mute_condition: Option<MuteCondition>,
    pub mute_target: Option<i64>,
    /// `times_seen` at the mute, or `users_seen` for the condition `users`.
    pub mute_baseline: Option<i64>,
    pub muted_at: Option<Timestamp>,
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
    /// The time of the delete. The issue is hidden, and the `PurgeIssue` job deletes its rows.
    pub deleted_at: Option<Timestamp>,
}

impl Issue {
    /// The `status` of a deleted issue. It is not an `IssueStatus`: no person can set it, and no list
    /// has it. The counts and the lists read the status in an index, so they hide the issue with no
    /// read of its row.
    pub const DELETED_STATUS: &'static str = "deleted";

    /// The issues that no person deleted. Each read of an issue by its id uses it.
    pub fn is_live() -> db::Condition {
        Issue::deleted_at.is_null()
    }

    /// The issue with this id, or `None` for a deleted issue.
    pub async fn find_live(id: IssueId) -> laravel::Result<Option<Self>> {
        Issue::query().filter(Issue::id.eq(id) & Issue::is_live()).first().await
    }

    /// The events or the users that count for the end of the mute until now. `None` for another mute,
    /// and for "in one hour", whose count goes up and down.
    pub fn mute_progress(&self) -> Option<i64> {
        let seen = match self.mute_condition? {
            MuteCondition::Events => self.times_seen,
            MuteCondition::Users => i64::from(self.users_seen),
            MuteCondition::EventsPerHour => return None,
        };

        Some((seen - self.mute_baseline?).max(0))
    }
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
