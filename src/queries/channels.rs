//! The reads of the notification channels of an organization.

use std::collections::HashMap;

use laravel::db;

use crate::alerts::senders::ChannelType;
use crate::models::{AlertRule, NotificationChannel, OrganizationId, ProjectId};
use crate::services::mail_health;

/// The channels of the organization, by name.
pub async fn for_organization(organization_id: OrganizationId) -> laravel::Result<Vec<NotificationChannel>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id))
        .order_by(NotificationChannel::name.asc())
        .get()
        .await
}

/// The channel of the organization, or `None` for a channel that does not exist and for a
/// channel of another organization.
pub async fn find_in_organization(
    organization_id: OrganizationId,
    channel_id: i64,
) -> laravel::Result<Option<NotificationChannel>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id) & NotificationChannel::id.eq(channel_id))
        .first()
        .await
}

/// The ids among `ids` of the channels of the organization.
pub async fn ids_in_organization(organization_id: OrganizationId, ids: Vec<i64>) -> laravel::Result<Vec<i64>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id) & NotificationChannel::id.is_in(ids))
        .pluck(NotificationChannel::id)
        .await
}

#[derive(db::FromRow)]
struct RuleCount {
    notification_channel_id: i64,
    rules: i64,
}

/// The number of alert rules of live projects that send to each channel. A channel with no rule is
/// not in the map.
pub async fn rule_counts(channel_ids: Vec<i64>) -> laravel::Result<HashMap<i64, i64>> {
    if channel_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let counts = db::query!(
        "SELECT l.notification_channel_id, COUNT(*) AS rules FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id JOIN projects p ON p.id = r.project_id \
         WHERE l.notification_channel_id IN ({...channel_ids}) AND p.deleted_at IS NULL \
         GROUP BY l.notification_channel_id"
    )
    .select_as::<RuleCount>()
    .await?;

    Ok(counts
        .into_iter()
        .map(|count| (count.notification_channel_id, count.rules))
        .collect())
}

/// The channels for the rules of a new project: the channels of the "New issues" and "Regressions"
/// rules of the other projects. A rule with an environment or a minimum level does not count, and a
/// threshold rule does not count. A team made such a rule for a special channel, for example a
/// pager. When no such rule has a channel, the new project gets each channel of the organization,
/// because too many messages are better than no message.
pub async fn for_new_project(organization_id: OrganizationId) -> laravel::Result<Vec<i64>> {
    let used = db::query!(
        "SELECT DISTINCT l.notification_channel_id FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id JOIN projects p ON p.id = r.project_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL \
         AND r.\"trigger\" IN ('new_issue', 'regression') AND r.environment IS NULL AND r.min_level IS NULL \
         ORDER BY l.notification_channel_id"
    )
    .select_as::<i64>()
    .await?;

    if !used.is_empty() {
        return Ok(used);
    }

    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id))
        .pluck(NotificationChannel::id)
        .await
}

/// Where the alerts of one project go.
#[derive(Debug)]
pub struct ProjectAlerts {
    pub has_active_rule: bool,
    /// The channels of the active rules, by name. An email channel is not in the list while the
    /// server sends no email. A paused channel is in the list, because a person paused it.
    pub channels: Vec<NotificationChannel>,
}

impl ProjectAlerts {
    /// Whether the project has alerts that no channel gets.
    pub fn reach_nobody(&self) -> bool {
        self.has_active_rule && self.channels.is_empty()
    }
}

pub async fn of_project(project_id: ProjectId) -> laravel::Result<ProjectAlerts> {
    let active = true;
    let channel_ids = db::query!(
        "SELECT DISTINCT l.notification_channel_id FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id \
         WHERE r.project_id = {project_id} AND r.is_active = {active}"
    )
    .select_as::<i64>()
    .await?;
    let mut channels = if channel_ids.is_empty() {
        Vec::new()
    } else {
        NotificationChannel::query()
            .filter(NotificationChannel::id.is_in(channel_ids))
            .order_by(NotificationChannel::name.asc())
            .get()
            .await?
    };

    if !mail_health::sends() {
        channels.retain(|channel| channel.channel_type != ChannelType::Email.as_str());
    }

    let has_active_rule = !channels.is_empty()
        || AlertRule::query()
            .filter(AlertRule::project_id.eq(project_id) & AlertRule::is_active.eq(true))
            .exists()
            .await?;

    Ok(ProjectAlerts {
        has_active_rule,
        channels,
    })
}
