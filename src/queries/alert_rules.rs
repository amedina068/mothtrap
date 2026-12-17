//! The reads of the alert rules of a project.

use crate::models::{AlertRule, AlertRuleChannel, ProjectId};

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
