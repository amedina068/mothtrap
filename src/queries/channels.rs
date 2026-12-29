//! The reads of the notification channels of an organization.

use std::collections::{BTreeSet, HashMap};

use laravel::db;
use serde::Serialize;

use crate::alerts::senders::ChannelType;
use crate::models::{AlertRule, AlertRuleChannel, NotificationChannel, OrganizationId, Project, ProjectId, SignalKind};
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

/// The number of alert rules of the projects that send to each channel. A channel with no rule is
/// not in the map.
pub async fn rule_counts(channel_ids: Vec<i64>, project_ids: &[ProjectId]) -> laravel::Result<HashMap<i64, i64>> {
    if channel_ids.is_empty() || project_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let counts = db::query!(
        "SELECT l.notification_channel_id, COUNT(*) AS rules FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id \
         WHERE l.notification_channel_id IN ({...channel_ids}) AND r.project_id IN ({...project_ids}) \
         GROUP BY l.notification_channel_id"
    )
    .select_as::<RuleCount>()
    .await?;

    Ok(counts
        .into_iter()
        .map(|count| (count.notification_channel_id, count.rules))
        .collect())
}

/// The one definition of a channel that can deliver: it is active, and it is not an email channel
/// on a server that sends no email. Each question "who gets this alert?" uses it: the rules that a
/// new channel joins, the channels of a new project, the pages and the messages.
fn can_deliver() -> db::Condition {
    let is_active = NotificationChannel::is_active.eq(true);

    if mail_health::sends() {
        is_active
    } else {
        is_active & !NotificationChannel::channel_type.eq(ChannelType::Email.as_str())
    }
}

/// The ids of the channels of the organization that can deliver.
pub async fn delivering_ids(organization_id: OrganizationId) -> laravel::Result<Vec<i64>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id) & can_deliver())
        .pluck(NotificationChannel::id)
        .await
}

#[derive(db::FromRow)]
struct ProjectChannel {
    project_id: ProjectId,
    notification_channel_id: i64,
}

/// The channels of the general rules of each live project of the organization: the active "New
/// issues" and "Regressions" rules. A rule with an environment or a minimum level and a threshold
/// rule do not count: a team made such a rule for a special channel, for example a pager. A project
/// with no such channel is not in the map.
async fn general_channels(organization_id: OrganizationId) -> laravel::Result<HashMap<ProjectId, BTreeSet<i64>>> {
    let active = true;
    let rows = db::query!(
        "SELECT DISTINCT r.project_id, l.notification_channel_id FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id JOIN projects p ON p.id = r.project_id \
         JOIN notification_channels c ON c.id = l.notification_channel_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL \
         AND r.is_active = {active} AND c.is_active = {active} \
         AND r.\"trigger\" IN ('new_issue', 'regression') AND r.environment IS NULL AND r.min_level IS NULL"
    )
    .select_as::<ProjectChannel>()
    .await?;
    let mut projects: HashMap<ProjectId, BTreeSet<i64>> = HashMap::new();

    for row in rows {
        projects
            .entry(row.project_id)
            .or_default()
            .insert(row.notification_channel_id);
    }

    Ok(projects)
}

/// The channels for the rules of a new project: the channels that each other project uses. An
/// agency can have one channel for each client, so a channel of only some projects can be the
/// channel of a client. If the projects have no common channel, the new project gets none, and its
/// setup guide asks for one.
///
/// Only the general rules count (`general_channels`). A project counts only when one of its
/// channels can deliver.
///
/// When no other project has a channel that can deliver, the new project gets each channel of the
/// organization that can. It also gets the common email channel, for the day that the server sends
/// email.
pub async fn for_new_project(organization_id: OrganizationId) -> laravel::Result<BTreeSet<i64>> {
    let projects = general_channels(organization_id).await?;
    let delivering: BTreeSet<i64> = delivering_ids(organization_id).await?.into_iter().collect();

    Ok(common_channels(&projects, &delivering))
}

/// Why a new rule that names no channel has none, so a person must act first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoChannel {
    /// The organization has no channel.
    Missing,
    /// No channel of the project, or of the organization, can deliver.
    Stopped {
        of_project: bool,
        /// Whether one of them is paused.
        paused: bool,
        /// Whether one of them is an email channel on a server that sends no email.
        no_email: bool,
    },
    /// The project has no channel, and the organization has more than one.
    Choose,
}

/// The channels of the general rules of the project (see `general_channels`), when one of them can
/// deliver. Else the only channel of the organization.
///
/// It never reads the channels of another project, because such a channel can belong to another
/// client. The errors of one client must not go to another one.
pub async fn for_new_rule(project: &Project) -> laravel::Result<Result<Vec<i64>, NoChannel>> {
    let channels = for_organization(project.organization_id).await?;
    let delivering = delivering_ids(project.organization_id).await?;
    let own_ids = general_channels_of(project.id).await?;
    let own: Vec<&NotificationChannel> = channels
        .iter()
        .filter(|channel| own_ids.contains(&channel.id))
        .collect();
    let delivers = |channel: &NotificationChannel| delivering.contains(&channel.id);
    let stopped = |channels: &[&NotificationChannel], of_project: bool| NoChannel::Stopped {
        of_project,
        paused: channels.iter().any(|channel| !channel.is_active),
        no_email: channels.iter().any(|channel| channel.is_active && !delivers(channel)),
    };

    if own.iter().any(|channel| delivers(channel)) {
        let active = own.iter().filter(|channel| channel.is_active);

        return Ok(Ok(active.map(|channel| channel.id).collect()));
    }

    if !own.is_empty() {
        return Ok(Err(stopped(&own, true)));
    }

    Ok(match channels.as_slice() {
        [] => Err(NoChannel::Missing),
        [only] if delivers(only) => Ok(vec![only.id]),
        all if delivering.is_empty() => Err(stopped(&all.iter().collect::<Vec<_>>(), false)),
        _ => Err(NoChannel::Choose),
    })
}

/// The channels of the general rules of one project, the paused channels included.
async fn general_channels_of(project_id: ProjectId) -> laravel::Result<Vec<i64>> {
    let rule_ids = AlertRule::query()
        .filter(
            AlertRule::project_id.eq(project_id)
                & AlertRule::is_active.eq(true)
                & AlertRule::trigger.is_in([SignalKind::NewIssue, SignalKind::Regression])
                & AlertRule::environment.is_null()
                & AlertRule::min_level.is_null(),
        )
        .pluck(AlertRule::id)
        .await?;

    if rule_ids.is_empty() {
        return Ok(Vec::new());
    }

    AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.is_in(rule_ids))
        .pluck(AlertRuleChannel::notification_channel_id)
        .await
}

fn common_channels(projects: &HashMap<ProjectId, BTreeSet<i64>>, delivering: &BTreeSet<i64>) -> BTreeSet<i64> {
    let common = |projects: Vec<&BTreeSet<i64>>| {
        projects
            .into_iter()
            .cloned()
            .reduce(|common, channels| &common & &channels)
            .unwrap_or_default()
    };
    let working: Vec<&BTreeSet<i64>> = projects
        .values()
        .filter(|channels| !channels.is_disjoint(delivering))
        .collect();

    if working.is_empty() {
        delivering | &common(projects.values().collect())
    } else {
        common(working)
    }
}

/// The active rules of a project that no channel delivers for, so their alerts reach nobody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SilentAlerts {
    /// The names of these rules.
    pub rules: Vec<String>,
    /// Whether these are all the active rules of the project.
    pub every: bool,
    /// Whether the organization has a channel that can deliver, so a person can choose it.
    pub has_channel: bool,
    /// The names of the paused channels of these rules.
    pub paused: Vec<String>,
    /// The names of their email channels, when the server sends no email. To turn on such a channel
    /// changes nothing, so it is not in `paused`.
    pub no_email: Vec<String>,
}

/// Where the alerts of one project go, for the setup guide and the page of the alert rules.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectAlerts {
    pub has_active_rule: bool,
    /// The channels of the active rules that can deliver, by name.
    pub channels: Vec<AlertChannel>,
    pub silent: Option<SilentAlerts>,
    /// The channels that a person can choose for the silent rules, by name. Empty when no rule is
    /// silent, and for a person who cannot choose.
    pub choices: Vec<ChannelChoice>,
}

/// Two channels can have one name and one visible target. A wrong choice sends the errors of one
/// client to another client, so each choice shows the projects that use it.
#[derive(Debug, Clone, Serialize)]
pub struct ChannelChoice {
    #[serde(flatten)]
    pub channel: AlertChannel,
    pub used_by: Option<UsedBy>,
}

/// The live projects with a rule that sends to a channel: the first one by name, and the number of
/// the others.
#[derive(Debug, Clone, Serialize)]
pub struct UsedBy {
    pub project: String,
    pub more: i64,
}

/// A channel with no secret part.
#[derive(Debug, Clone, Serialize)]
pub struct AlertChannel {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub channel_type: String,
    pub target: String,
    pub last_error: Option<String>,
}

impl From<NotificationChannel> for AlertChannel {
    fn from(channel: NotificationChannel) -> Self {
        Self {
            id: channel.id,
            target: ChannelType::parse(&channel.channel_type)
                .map(|kind| kind.target(&channel.config))
                .unwrap_or_default(),
            name: channel.name,
            channel_type: channel.channel_type,
            last_error: channel.last_error,
        }
    }
}

#[derive(db::FromRow)]
struct RuleLink {
    id: i64,
    name: String,
    notification_channel_id: Option<i64>,
}

/// The active rules of a project.
struct ActiveRules {
    /// The number of rules.
    count: usize,
    /// The names of the rules with no channel that can deliver.
    silent: Vec<String>,
    /// The ids of the channels of the silent rules.
    blocked_ids: Vec<i64>,
    /// The ids of the channels that can deliver.
    channel_ids: Vec<i64>,
}

/// Two queries, each on an index, so the issue list can ask it on each visit.
async fn active_rules(project_id: ProjectId) -> laravel::Result<ActiveRules> {
    let active = true;
    let links = db::query!(
        "SELECT r.id, r.name, l.notification_channel_id FROM alert_rules r \
         LEFT JOIN alert_rule_channel l ON l.alert_rule_id = r.id \
         WHERE r.project_id = {project_id} AND r.is_active = {active} ORDER BY r.name, r.id"
    )
    .select_as::<RuleLink>()
    .await?;
    let linked: Vec<i64> = links.iter().filter_map(|link| link.notification_channel_id).collect();
    let channel_ids = if linked.is_empty() {
        Vec::new()
    } else {
        NotificationChannel::query()
            .filter(NotificationChannel::id.is_in(linked) & can_deliver())
            .pluck(NotificationChannel::id)
            .await?
    };
    let rules: Vec<&[RuleLink]> = links.chunk_by(|a, b| a.id == b.id).collect();
    let count = rules.len();
    let silent: Vec<&[RuleLink]> = rules
        .into_iter()
        .filter(|links| {
            !links
                .iter()
                .any(|link| link.notification_channel_id.is_some_and(|id| channel_ids.contains(&id)))
        })
        .collect();

    Ok(ActiveRules {
        count,
        silent: silent.iter().map(|links| links[0].name.clone()).collect(),
        blocked_ids: silent
            .iter()
            .flat_map(|links| links.iter())
            .filter_map(|link| link.notification_channel_id)
            .collect(),
        channel_ids,
    })
}

/// The rules of the project whose alerts reach nobody, or `None` when each active rule has a
/// channel that can deliver.
pub async fn silent_alerts(project: &Project) -> laravel::Result<Option<SilentAlerts>> {
    silent(active_rules(project.id).await?, project.organization_id).await
}

async fn silent(rules: ActiveRules, organization_id: OrganizationId) -> laravel::Result<Option<SilentAlerts>> {
    if rules.silent.is_empty() {
        return Ok(None);
    }

    let (no_email, paused) = blocked(rules.blocked_ids).await?;

    Ok(Some(SilentAlerts {
        paused,
        no_email,
        every: rules.silent.len() == rules.count,
        rules: rules.silent,
        has_channel: NotificationChannel::query()
            .filter(NotificationChannel::organization_id.eq(organization_id) & can_deliver())
            .exists()
            .await?,
    }))
}

#[derive(db::FromRow)]
struct BlockedChannel {
    name: String,
    r#type: String,
}

/// The names of channels that cannot deliver: the email channels of a server that sends no email,
/// and the paused channels.
async fn blocked(channel_ids: Vec<i64>) -> laravel::Result<(Vec<String>, Vec<String>)> {
    if channel_ids.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let channels =
        db::query!("SELECT name, type FROM notification_channels WHERE id IN ({...channel_ids}) ORDER BY name, id")
            .select_as::<BlockedChannel>()
            .await?;
    let (no_email, paused): (Vec<_>, Vec<_>) = channels
        .into_iter()
        .partition(|channel| channel.r#type == ChannelType::Email.as_str() && !mail_health::sends());
    let names = |channels: Vec<BlockedChannel>| channels.into_iter().map(|channel| channel.name).collect();

    Ok((names(no_email), names(paused)))
}

#[derive(db::FromRow)]
struct ChannelUse {
    notification_channel_id: i64,
    project: String,
    projects: i64,
}

/// The projects that use each channel of the organization, in one query. A channel with no project
/// is not in the map.
async fn uses(organization_id: OrganizationId) -> laravel::Result<HashMap<i64, UsedBy>> {
    let uses = db::query!(
        "SELECT l.notification_channel_id, MIN(p.name) AS project, COUNT(DISTINCT p.id) AS projects \
         FROM alert_rule_channel l \
         JOIN alert_rules r ON r.id = l.alert_rule_id JOIN projects p ON p.id = r.project_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL \
         GROUP BY l.notification_channel_id"
    )
    .select_as::<ChannelUse>()
    .await?;

    Ok(uses
        .into_iter()
        .map(|channel| {
            let used_by = UsedBy {
                project: channel.project,
                more: channel.projects - 1,
            };

            (channel.notification_channel_id, used_by)
        })
        .collect())
}

/// The channels of the organization that can deliver, each with its projects.
async fn choices(organization_id: OrganizationId) -> laravel::Result<Vec<ChannelChoice>> {
    let channels = by_name(NotificationChannel::organization_id.eq(organization_id) & can_deliver()).await?;
    let mut uses = uses(organization_id).await?;

    Ok(channels
        .into_iter()
        .map(|channel| ChannelChoice {
            used_by: uses.remove(&channel.id),
            channel,
        })
        .collect())
}

/// `can_manage` tells whether the person can choose a channel for the silent rules.
pub async fn of_project(project: &Project, can_manage: bool) -> laravel::Result<ProjectAlerts> {
    let rules = active_rules(project.id).await?;
    let has_active_rule = rules.count > 0;
    let channels = by_name(NotificationChannel::id.is_in(rules.channel_ids.clone())).await?;
    let silent = silent(rules, project.organization_id).await?;
    let choices = if silent.is_some() && can_manage {
        choices(project.organization_id).await?
    } else {
        Vec::new()
    };

    Ok(ProjectAlerts {
        has_active_rule,
        channels,
        silent,
        choices,
    })
}

async fn by_name(channels: db::Condition) -> laravel::Result<Vec<AlertChannel>> {
    Ok(NotificationChannel::query()
        .filter(channels)
        .order_by(NotificationChannel::name.asc())
        .order_by(NotificationChannel::id.asc())
        .get()
        .await?
        .into_iter()
        .map(AlertChannel::from)
        .collect())
}
