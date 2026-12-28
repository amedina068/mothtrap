//! Checks, creates and saves the alert rules of a project. A rule and its channel links are one
//! transaction.

use laravel::db;
use laravel::model::{create, update};
use laravel::validation::{InvalidInput, Sometimes, Validate};

use crate::models::{AlertRule, AlertRuleChannel, Level, OrganizationId, Project, ProjectId, SignalKind};
use crate::queries;
use crate::queries::alert_rules::{OrganizationRule, RuleWithChannels};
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

/// The cooldown when the caller gives none. The form of the dashboard starts with it too.
pub const COOLDOWN_MINUTES: i32 = 60;

/// A rule as the caller sends it, for the form of the dashboard, the REST API and the MCP tools.
/// The extractor of each handler checks the user and the role before validation.
#[laravel::input]
#[validate(anyone)]
#[derive(Debug, Clone)]
pub struct RuleInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, one_of(["new_issue", "regression", "threshold"]))]
    pub trigger: SignalKind,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_000_000))]
    pub threshold_count: Option<i32>,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_080))]
    pub threshold_window_minutes: Option<i32>,
    #[validate(max_length(64))]
    pub environment: Option<String>,
    pub min_level: Option<Level>,
    /// Missing is `COOLDOWN_MINUTES`. An empty field of the form is an error.
    #[validate(required, min_value(0), max_value(10_080))]
    pub cooldown_minutes: Sometimes<i32>,
    pub is_active: Option<bool>,
    #[validate(present)]
    pub channel_ids: Vec<i64>,
}

impl RuleInput {
    /// The values of the rule, after a check that each channel belongs to the organization of the
    /// project.
    pub async fn values(self, organization_id: OrganizationId) -> laravel::Result<RuleValues> {
        let known = queries::channels::ids_in_organization(organization_id, self.channel_ids.clone()).await?;
        let mut errors = InvalidInput::new();

        for (index, channel_id) in self.channel_ids.iter().enumerate() {
            if !known.contains(channel_id) {
                errors.add(
                    format!("channel_ids.{index}"),
                    format!("The selected channel_ids.{index} is invalid."),
                );
            }
        }

        if !errors.is_empty() {
            return Err(errors.into());
        }

        Ok(RuleValues {
            name: self.name,
            trigger: self.trigger,
            threshold_count: self.threshold_count,
            threshold_window_minutes: self.threshold_window_minutes,
            environment: self.environment,
            min_level: self.min_level,
            cooldown_minutes: self.cooldown_minutes.present().copied().unwrap_or(COOLDOWN_MINUTES),
            is_active: self.is_active.unwrap_or(true),
            channel_ids: self.channel_ids,
        })
    }
}

/// A change of some fields of a rule. A missing field keeps the stored value.
#[laravel::input]
#[validate(anyone)]
#[derive(Debug, Clone)]
pub struct RuleChanges {
    #[validate(required)]
    pub name: Sometimes<String>,
    #[validate(required)]
    pub trigger: Sometimes<SignalKind>,
    pub threshold_count: Sometimes<Option<i32>>,
    pub threshold_window_minutes: Sometimes<Option<i32>>,
    pub environment: Sometimes<Option<String>>,
    pub min_level: Sometimes<Option<Level>>,
    #[validate(required)]
    pub cooldown_minutes: Sometimes<i32>,
    #[validate(required)]
    pub is_active: Sometimes<bool>,
    #[validate(present)]
    pub channel_ids: Sometimes<Vec<i64>>,
}

impl RuleChanges {
    /// The full rule after the change, with the same checks as a new rule.
    pub async fn onto(self, current: RuleWithChannels) -> laravel::Result<RuleInput> {
        fn or<T>(change: Sometimes<T>, stored: T) -> T {
            match change {
                Sometimes::Present(value) => value,
                Sometimes::Missing => stored,
            }
        }

        let RuleWithChannels { rule, channel_ids } = current;
        let input = RuleInput {
            name: or(self.name, rule.name),
            trigger: or(self.trigger, rule.trigger),
            threshold_count: or(self.threshold_count, rule.threshold_count),
            threshold_window_minutes: or(self.threshold_window_minutes, rule.threshold_window_minutes),
            environment: or(self.environment, rule.environment),
            min_level: or(self.min_level, rule.min_level),
            cooldown_minutes: Sometimes::Present(or(self.cooldown_minutes, rule.cooldown_minutes)),
            is_active: Some(or(self.is_active, rule.is_active)),
            channel_ids: or(self.channel_ids, channel_ids),
        };
        input.validate().await?;

        Ok(input)
    }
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

    /// Whether the rule fires for the same events. The name, the cooldown and the channels do not
    /// count.
    fn is_for_the_events_of(&self, rule: &AlertRule) -> bool {
        self.trigger == rule.trigger
            && self.threshold_count == rule.threshold_count
            && self.threshold_window_minutes == rule.threshold_window_minutes
            && self.environment == rule.environment
            && self.min_level == rule.min_level
    }
}

pub async fn create_alert_rule(project_id: ProjectId, values: RuleValues) -> laravel::Result<AlertRule> {
    let values = values.normalized();

    transaction::write(async move |_| insert(project_id, &values).await).await
}

/// The rule of the project for the same events, an active one first.
pub async fn find_same_rule(project_id: ProjectId, values: &RuleValues) -> laravel::Result<Option<AlertRule>> {
    let values = values.clone().normalized();
    let rules = AlertRule::query()
        .filter(AlertRule::project_id.eq(project_id) & AlertRule::trigger.eq(values.trigger))
        .order_by(AlertRule::is_active.desc())
        .order_by(AlertRule::id.asc())
        .get()
        .await?;

    Ok(rules.into_iter().find(|rule| values.is_for_the_events_of(rule)))
}

/// Creates the rule when the project has no rule for the same events. Else it returns the present
/// rule and `false`, and changes nothing. Two calls at the same time make one rule.
pub async fn create_missing_alert_rule(
    project_id: ProjectId,
    values: RuleValues,
) -> laravel::Result<(AlertRule, bool)> {
    let values = values.normalized();

    transaction::write(async move |_| {
        // On Postgres, the second of two calls waits here for the first one.
        Project::query()
            .filter(Project::id.eq(project_id))
            .lock_for_update()
            .first()
            .await?;

        if let Some(rule) = find_same_rule(project_id, &values).await? {
            return Ok((rule, false));
        }

        Ok((insert(project_id, &values).await?, true))
    })
    .await
}

async fn insert(project_id: ProjectId, values: &RuleValues) -> laravel::Result<AlertRule> {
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
