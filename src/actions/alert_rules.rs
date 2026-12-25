//! Creates and saves the alert rules of a project. A rule and its channel links are one
//! transaction.

use laravel::db;
use laravel::model::{create, update};

use crate::models::{AlertRule, AlertRuleChannel, Level, OrganizationId, ProjectId, SignalKind};
use crate::queries;
use crate::queries::alert_rules::OrganizationRule;
use crate::support::transaction;

/// The rules of a new project. The migration `add_regressions_rules` gives the second one to the
/// projects of an older version.
const DEFAULT_RULES: [(&str, SignalKind); 2] = [
    ("New issues", SignalKind::NewIssue),
    ("Regressions", SignalKind::Regression),
];

/// Creates the rules of a new project, with the channels of `queries::channels::for_new_project`.
/// Call it in the transaction that creates the project.
pub async fn create_default_rules(organization_id: OrganizationId, project_id: ProjectId) -> laravel::Result<()> {
    let channel_ids: Vec<i64> = queries::channels::for_new_project(organization_id)
        .await?
        .into_iter()
        .collect();

    for (name, trigger) in DEFAULT_RULES {
        let rule = create!(AlertRule {
            project_id,
            name,
            trigger,
        })
        .await?;
        sync_channels(rule.id, &channel_ids).await?;
    }

    Ok(())
}

/// Adds the channel to the rules. A rule that has the channel keeps it.
pub async fn add_channel(channel_id: i64, rules: &[OrganizationRule]) -> laravel::Result<()> {
    if rules.is_empty() {
        return Ok(());
    }

    let rule_ids: Vec<i64> = rules.iter().map(|rule| rule.id).collect();
    db::query!(
        "INSERT INTO alert_rule_channel (alert_rule_id, notification_channel_id) \
         SELECT id, {channel_id} FROM alert_rules WHERE id IN ({...rule_ids}) ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}

/// The values of a rule, after validation.
#[derive(Debug, Clone)]
pub struct RuleValues {
    pub name: String,
    pub trigger: SignalKind,
    pub threshold_count: Option<i32>,
    pub threshold_window_minutes: Option<i32>,
    pub environment: Option<String>,
    pub min_level: Option<Level>,
    pub cooldown_minutes: i32,
    pub is_active: bool,
    pub channel_ids: Vec<i64>,
}

impl RuleValues {
    /// The threshold values only for a threshold rule. An empty environment is `None`.
    fn normalized(mut self) -> Self {
        if self.trigger != SignalKind::Threshold {
            self.threshold_count = None;
            self.threshold_window_minutes = None;
        }

        self.name = self.name.trim().to_owned();
        self.environment = self.environment.filter(|environment| !environment.is_empty());

        self
    }
}

pub async fn create_alert_rule(project_id: ProjectId, values: RuleValues) -> laravel::Result<AlertRule> {
    let values = values.normalized();

    transaction::write(async move |_| {
        let rule = create!(AlertRule {
            project_id,
            name: &values.name,
            trigger: values.trigger,
            threshold_count: values.threshold_count,
            threshold_window_minutes: values.threshold_window_minutes,
            environment: values.environment.clone(),
            min_level: values.min_level,
            cooldown_minutes: values.cooldown_minutes,
            is_active: values.is_active,
        })
        .await?;

        sync_channels(rule.id, &values.channel_ids).await?;

        Ok(rule)
    })
    .await
}

pub async fn update_alert_rule(rule: &mut AlertRule, values: RuleValues) -> laravel::Result<()> {
    let values = values.normalized();
    let rule_id = rule.id;
    let current = rule.clone();

    // A copy of the rule, so the transaction can run again.
    *rule = transaction::write(async move |_| {
        let mut rule = current;

        update!(rule {
            name: &values.name,
            trigger: values.trigger,
            threshold_count: values.threshold_count,
            threshold_window_minutes: values.threshold_window_minutes,
            environment: values.environment.clone(),
            min_level: values.min_level,
            cooldown_minutes: values.cooldown_minutes,
            is_active: values.is_active,
        })
        .await?;

        sync_channels(rule_id, &values.channel_ids).await?;

        Ok(rule)
    })
    .await?;

    Ok(())
}

/// Makes the channel links of the rule equal to `channel_ids`.
async fn sync_channels(rule_id: i64, channel_ids: &[i64]) -> laravel::Result<()> {
    AlertRuleChannel::query()
        .filter(
            AlertRuleChannel::alert_rule_id.eq(rule_id)
                & !AlertRuleChannel::notification_channel_id.is_in(channel_ids.to_vec()),
        )
        .delete()
        .await?;

    let linked: Vec<i64> = AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.eq(rule_id))
        .pluck(AlertRuleChannel::notification_channel_id)
        .await?;

    let mut added = Vec::new();

    for channel_id in channel_ids {
        if !linked.contains(channel_id) && !added.contains(channel_id) {
            added.push(*channel_id);
            create!(AlertRuleChannel {
                alert_rule_id: rule_id,
                notification_channel_id: *channel_id,
            })
            .await?;
        }
    }

    Ok(())
}

/// Turns the rule on or off. The channel links do not change.
pub async fn set_active(rule: &mut AlertRule, is_active: bool) -> laravel::Result<()> {
    update!(rule { is_active }).await
}

/// Deletes a rule. Its channel links go with it (the foreign key cascades).
pub async fn delete_alert_rule(rule: AlertRule) -> laravel::Result<()> {
    rule.delete().await?;

    Ok(())
}
