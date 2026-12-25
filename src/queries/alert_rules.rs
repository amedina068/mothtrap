//! The reads of the alert rules of a project.

use laravel::db;

use crate::models::{AlertRule, AlertRuleChannel, OrganizationId, ProjectId};

/// A rule and the ids of its channels, in id order.
#[derive(Debug, Clone)]
pub struct RuleWithChannels {
    pub rule: AlertRule,
    pub channel_ids: Vec<i64>,
}

/// The rules of the project by name, each with its channels. Two queries for all the rules.
pub async fn for_project(project_id: ProjectId) -> laravel::Result<Vec<RuleWithChannels>> {
    let rules = AlertRule::query()
        .filter(AlertRule::project_id.eq(project_id))
        .order_by(AlertRule::name.asc())
        .get()
        .await?;
    let rule_ids: Vec<i64> = rules.iter().map(|rule| rule.id).collect();
    let links = if rule_ids.is_empty() {
        Vec::new()
    } else {
        AlertRuleChannel::query()
            .filter(AlertRuleChannel::alert_rule_id.is_in(rule_ids))
            .order_by(AlertRuleChannel::notification_channel_id.asc())
            .get()
            .await?
    };

    Ok(rules
        .into_iter()
        .map(|rule| RuleWithChannels {
            channel_ids: links
                .iter()
                .filter(|link| link.alert_rule_id == rule.id)
                .map(|link| link.notification_channel_id)
                .collect(),
            rule,
        })
        .collect())
}

/// The rule of the project, or `None` for a rule of another project.
pub async fn find(project_id: ProjectId, rule_id: i64) -> laravel::Result<Option<AlertRule>> {
    AlertRule::query()
        .filter(AlertRule::project_id.eq(project_id) & AlertRule::id.eq(rule_id))
        .first()
        .await
}

/// A rule of an organization, as one channel sees it.
#[derive(Debug, Clone, db::FromRow)]
pub struct OrganizationRule {
    pub id: i64,
    pub name: String,
    pub project_id: ProjectId,
    pub project_name: String,
    /// 1 when a channel of the rule can deliver, else 0.
    pub delivered: i32,
    /// 1 when the rule sends to the channel, else 0.
    pub linked: i64,
}

/// The rules of the live projects of the organization, by project and name. `linked` tells which
/// rules send to `channel_id`. `delivering` has the ids of the channels that can deliver
/// (`queries::channels::delivering_ids`).
pub async fn for_channel(
    organization_id: OrganizationId,
    channel_id: i64,
    delivering: &[i64],
) -> laravel::Result<Vec<OrganizationRule>> {
    // SQL refuses an empty list, and no channel has the id 0. The subquery of `delivered` does not
    // use the row of the rule, so the database reads the list one time.
    let delivering: Vec<i64> = delivering.iter().copied().chain([0]).collect();

    db::query!(
        "SELECT r.id, r.name, r.project_id, p.name AS project_name, \
         CASE WHEN r.id IN (SELECT l.alert_rule_id FROM alert_rule_channel l \
          WHERE l.notification_channel_id IN ({...delivering})) THEN 1 ELSE 0 END AS delivered, \
         (SELECT COUNT(*) FROM alert_rule_channel l \
          WHERE l.alert_rule_id = r.id AND l.notification_channel_id = {channel_id}) AS linked \
         FROM alert_rules r JOIN projects p ON p.id = r.project_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL \
         ORDER BY p.name, p.id, r.name, r.id"
    )
    .select_as::<OrganizationRule>()
    .await
}

/// The number of rules of the live projects of the organization.
pub async fn count_in_organization(organization_id: OrganizationId) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT COUNT(*) FROM alert_rules r JOIN projects p ON p.id = r.project_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default())
}
