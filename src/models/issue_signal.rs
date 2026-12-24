use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{IssueId, ProjectId, SignalKind};

/// The ingest inserts a signal for a new issue, a regression, a threshold or an escalation (an
/// event raised the level of the issue). The alert dispatcher of the app writes `processed_at` and
/// `attempts`.
#[model]
pub struct IssueSignal {
    pub id: i64,
    pub project_id: ProjectId,
    pub issue_id: IssueId,
    pub kind: SignalKind,
    pub event_id: Option<Uuid>,
    pub alert_rule_id: Option<i64>,
    pub data: Option<serde_json::Value>,
    pub created_at: Timestamp,
    pub processed_at: Option<Timestamp>,
    #[default]
    pub attempts: i16,
}
