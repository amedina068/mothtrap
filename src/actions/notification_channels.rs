//! Creates and saves the notification channels of an organization. The channel type makes the
//! config: see `alerts::senders`.

use std::collections::HashSet;

use laravel::model::{create, update};
use serde_json::Value;

use crate::actions::{alert_incidents, alert_rules, last_owner};
use crate::alerts::senders::{ChannelType, ConfigInput, pagerduty};
use crate::models::{NotificationChannel, OrganizationId, ProjectId};
use crate::queries;
use crate::queries::alert_rules::OrganizationRule;
use crate::support::transaction;

/// The most characters of a name, as the form of a channel accepts.
const NAME_LIMIT: usize = 255;

/// The result of a save. `new_secret` holds a webhook signing secret that the save made, so the
/// page can show it one time. `leaves_incidents` is true when the save changed the integration key of a
/// PagerDuty channel with open incidents, because the new key cannot close them.
pub struct SavedChannel {
    pub channel: NotificationChannel,
    pub new_secret: Option<String>,
    pub leaves_incidents: bool,
}

/// A new channel, and the rules of its organization.
pub struct NewChannel {
    pub saved: SavedChannel,
    pub rules: ChannelRules,
}

/// The rules of an organization, or of one of its projects, after a channel joined some of them.
pub struct ChannelRules {
    /// The rules that got the channel now.
    pub added: Vec<OrganizationRule>,
    /// The number of rules that had the channel before.
    pub kept: usize,
    /// The number of other rules, which do not send to the channel.
    pub others: usize,
    /// Whether the channel can deliver. If not, its rules send it nothing.
    pub delivers: bool,
}

/// Creates a channel and adds it to each rule that reaches nobody, so the alerts go out with no
/// other step. A rule with a channel that can deliver does not change, because a team selected that
/// channel. A rule keeps its paused channel and its email channel on a server with no email.
///
/// With a `project`, the channel joins only the rules of this project. The person added it there, and
/// the channel of one client must not get the errors of the project of another client. The page made
/// the name, so a name that exists gets a number.
pub async fn create_channel(
    organization_id: OrganizationId,
    channel_type: ChannelType,
    name: &str,
    input: &ConfigInput,
    project: Option<ProjectId>,
) -> laravel::Result<NewChannel> {
    let config = channel_type.config(input, None)?;
    let new_secret = new_secret(&config, None);
    let name = name.trim().to_owned();

    // The organization lock makes this run before or after the create of a project. Else a new
    // project and a new channel can miss each other.
    transaction::write(async move |_| {
        last_owner::lock_organizations(&[organization_id]).await?;

        let name = if project.is_some() {
            free_name(organization_id, name).await?
        } else {
            name
        };
        let channel = create!(NotificationChannel {
            organization_id,
            channel_type: channel_type.as_str(),
            name: &name,
            config: Value::Object(config),
            is_active: true,
        })
        .await?;
        let rules = join_rules(&channel, project, |rule| rule.delivered == 0).await?;

        Ok(NewChannel {
            saved: SavedChannel {
                channel,
                new_secret,
                leaves_incidents: false,
            },
            rules,
        })
    })
    .await
}

/// The name, or the name with the first free number: "Slack (Shop) 2".
async fn free_name(organization_id: OrganizationId, name: String) -> laravel::Result<String> {
    let names: HashSet<String> = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id))
        .pluck(NotificationChannel::name)
        .await?
        .into_iter()
        .collect();
    let mut free = name.clone();
    let mut number = 1;

    while names.contains(&free) {
        number += 1;
        let suffix = format!(" {number}");
        free = name
            .chars()
            .take(NAME_LIMIT - suffix.len())
            .chain(suffix.chars())
            .collect();
    }

    Ok(free)
}

/// Adds the channel to each rule of the organization.
pub async fn add_to_all_rules(channel: &NotificationChannel) -> laravel::Result<ChannelRules> {
    join_rules(channel, None, |_| true).await
}

/// Adds the channel to the rules of the project that reach nobody.
pub async fn use_channel(channel: &NotificationChannel, project: ProjectId) -> laravel::Result<ChannelRules> {
    join_rules(channel, Some(project), |rule| rule.delivered == 0).await
}

/// Adds the channel to the rules that `joins` accepts and that do not have the channel. With a
/// `project`, it changes and counts only the rules of this project.
async fn join_rules(
    channel: &NotificationChannel,
    project: Option<ProjectId>,
    joins: impl Fn(&OrganizationRule) -> bool,
) -> laravel::Result<ChannelRules> {
    let delivering = queries::channels::delivering_ids(channel.organization_id).await?;
    let mut rules = queries::alert_rules::for_channel(channel.organization_id, channel.id, &delivering).await?;
    rules.retain(|rule| project.is_none_or(|project| rule.project_id == project));
    let (kept, rules): (Vec<_>, Vec<_>) = rules.into_iter().partition(|rule| rule.linked > 0);
    let (added, others): (Vec<_>, Vec<_>) = rules.into_iter().partition(joins);
    alert_rules::add_channel(channel.id, &added).await?;

    Ok(ChannelRules {
        added,
        kept: kept.len(),
        others: others.len(),
        delivers: delivering.contains(&channel.id),
    })
}

pub async fn update_channel(
    mut channel: NotificationChannel,
    name: &str,
    is_active: Option<bool>,
    input: &ConfigInput,
) -> laravel::Result<SavedChannel> {
    let previous: Value = (*channel.config).clone();
    let config = match ChannelType::parse(&channel.channel_type) {
        Some(channel_type) => channel_type.config(input, Some(&previous))?,
        None => previous.as_object().cloned().unwrap_or_default(),
    };
    let new_secret = new_secret(&config, Some(&previous));
    let is_active = is_active.unwrap_or(channel.is_active);

    update!(channel {
        name: name.trim(),
        config: Value::Object(config),
        is_active,
    })
    .await?;

    let new_key = pagerduty::stored_key(&previous) != pagerduty::stored_key(&channel.config);
    let leaves_incidents = new_key && alert_incidents::any_open(channel.id).await?;

    Ok(SavedChannel {
        channel,
        new_secret,
        leaves_incidents,
    })
}

/// The signing secret of the config when it differs from the stored one.
fn new_secret(config: &serde_json::Map<String, Value>, previous: Option<&Value>) -> Option<String> {
    let secret = config.get("secret").and_then(Value::as_str)?;
    let old = previous
        .and_then(|previous| previous.get("secret"))
        .and_then(Value::as_str);

    (Some(secret) != old).then(|| secret.to_owned())
}

/// Deletes a channel. Its rule links go with it (the foreign key cascades). The open incidents of a
/// PagerDuty channel stay open in PagerDuty: their errors are not corrected, and the delete removes the
/// key that can close them.
pub async fn delete_channel(channel: NotificationChannel) -> laravel::Result<()> {
    channel.delete().await?;

    Ok(())
}
