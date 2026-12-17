use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{Level, ProjectId, SignalKind};

#[model]
pub struct AlertRule {
    pub id: i64,
    pub project_id: ProjectId,
    pub name: String,
    pub trigger: SignalKind,
    pub threshold_count: Option<i32>,
    pub threshold_window_minutes: Option<i32>,
    pub environment: Option<String>,
    pub min_level: Option<Level>,
    #[default]
    pub cooldown_minutes: i32,
    #[default]
    pub is_active: bool,
    pub last_fired_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The channels of an alert rule. The real primary key is `(alert_rule_id,
/// notification_channel_id)`. The model key is `alert_rule_id` only, so read these rows with
/// queries, and never update or delete one model.
#[model(table = "alert_rule_channel")]
pub struct AlertRuleChannel {
    #[key]
    pub alert_rule_id: i64,
    pub notification_channel_id: i64,
}
