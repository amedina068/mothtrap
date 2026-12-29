//! The notification channels of the organization. The alert rules of each project send to them.
//! Admins and owners change them. Every member reads the list, with a masked target and no
//! stored secret.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Rules, ValidatesRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::notification_channels::{
    ChannelRules, SavedChannel, add_to_all_rules, create_channel, delete_channel, update_channel, use_channel,
};
use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::alerts::message::AlertMessage;
use crate::alerts::rules;
use crate::alerts::senders::{self, ChannelType, ConfigInput, EMAIL_FIX};
use crate::http::access::{Denial, ManagedChannel, NotAuthorized, ProjectManager};
use crate::models::{NotificationChannel, OrganizationId, Project, ProjectId, Role, User};
use crate::queries;
use crate::queries::alert_rules::OrganizationRule;
use crate::services::current_organization::{self, Membership};
use crate::services::{mail_health, project_access};
use crate::support::utc;

/// PagerDuty ignores a close with another integration key than the key of the incident.
const OLD_KEY_INCIDENTS: &str = "Channel saved. Mothtrap cannot close the incidents of the old integration key. If they are open, close them in PagerDuty.";

/// The most rules that a message names.
const NAMED_RULES: usize = 3;

/// One row of the channel list. A list of fields, not the model, so the config never reaches the
/// page.
#[derive(Debug, Serialize)]
struct ChannelRow {
    id: i64,
    #[serde(rename = "type")]
    channel_type: String,
    name: String,
    is_active: bool,
    target: String,
    editable: Option<Value>,
    last_error: Option<String>,
    last_error_at: Option<String>,
    rules_count: i64,
    /// The other rules of the projects that the user can open.
    other_rules_count: i64,
}

/// `GET /channels`. The counts have only the rules of the projects that the user can open, so they do
/// not show that another project exists.
pub async fn index(Authenticated(user): Authenticated<User>, membership: Membership) -> laravel::Result<Page> {
    let can_manage = membership.has_role(Role::Admin);
    let channels = queries::channels::for_organization(membership.organization.id).await?;
    let project_ids: Vec<ProjectId> = queries::projects::visible_in_organization(membership.organization.id, user.id)
        .await?
        .into_iter()
        .map(|project| project.id)
        .collect();
    let counts =
        queries::channels::rule_counts(channels.iter().map(|channel| channel.id).collect(), &project_ids).await?;
    let all_rules = queries::alert_rules::count_in_projects(&project_ids).await?;

    let rows: Vec<ChannelRow> = channels
        .into_iter()
        .map(|channel| {
            let channel_type = ChannelType::parse(&channel.channel_type);
            let rules_count = counts.get(&channel.id).copied().unwrap_or_default();

            ChannelRow {
                id: channel.id,
                target: channel_type
                    .map(|kind| kind.target(&channel.config))
                    .unwrap_or_default(),
                editable: channel_type
                    .filter(|_| can_manage)
                    .map(|kind| kind.editable(&channel.config)),
                rules_count,
                other_rules_count: all_rules - rules_count,
                channel_type: channel.channel_type,
                name: channel.name,
                is_active: channel.is_active,
                last_error: channel.last_error,
                last_error_at: channel.last_error_at.map(utc::iso),
            }
        })
        .collect();

    Ok(inertia::render(
        "channels/Index",
        props! {
            channels => rows,
            types => senders::types(),
            fields => senders::all_fields(),
            can => json!({ "manage": can_manage }),
        },
    ))
}

/// The form of a new channel. `store` checks the role before it reads the form.
#[laravel::input]
pub struct StoreChannel {
    #[serde(rename = "type")]
    #[validate(required)]
    channel_type: ChannelType,
    #[validate(required, max_length(255))]
    name: String,
    is_active: Option<bool>,
    address: Option<String>,
    url: Option<String>,
    rotate_secret: Option<bool>,
    bot_token: Option<String>,
    chat_id: Option<String>,
    routing_key: Option<String>,
    region: Option<String>,
}

impl ValidatesRequest for StoreChannel {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules::for_type(rules, self.channel_type, None))
    }
}

/// The form of a saved channel. The type cannot change. The `ManagedChannel` argument of `update`
/// checks the role and finds the channel.
#[laravel::input]
pub struct UpdateChannel {
    #[serde(rename = "type")]
    #[validate(prohibited)]
    channel_type: Option<String>,
    #[validate(required, max_length(255))]
    name: String,
    is_active: Option<bool>,
    address: Option<String>,
    url: Option<String>,
    rotate_secret: Option<bool>,
    bot_token: Option<String>,
    chat_id: Option<String>,
    routing_key: Option<String>,
    region: Option<String>,
}

impl ValidatesRequest for UpdateChannel {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let channel = &request
            .extension::<ManagedChannel>()
            .or_abort(StatusCode::NOT_FOUND)?
            .channel;

        Ok(match ChannelType::parse(&channel.channel_type) {
            Some(channel_type) => rules::for_type(rules, channel_type, Some(&channel.config)),
            None => rules,
        })
    }
}

/// The project that the setup guide and the page of the alert rules send with a new channel.
#[laravel::input]
struct ChannelProject {
    project_id: Option<i64>,
}

/// The organization of a new channel, and its project if the form has one: the organization of the
/// project, or else the current organization. A user in two organizations can open the projects of both.
///
/// A project that the user cannot manage answers 404. With no project, a role below admin gets the
/// 403 "This action is unauthorized.", as the form check of the PHP app answered.
async fn organization_of(user: &User, project_id: Option<i64>) -> laravel::Result<(OrganizationId, Option<Project>)> {
    let Some(project_id) = project_id else {
        let membership = current_organization::for_user_or_fail(user).await?;

        return if membership.has_role(Role::Admin) {
            Ok((membership.organization.id, None))
        } else {
            Err(NotAuthorized::error())
        };
    };
    let project = Project::find(ProjectId::new(project_id)).await?.or_abort(404)?;

    if project_access::view(user, &project).await? < project_access::MANAGE {
        laravel::abort!(404);
    }

    Ok((project.organization_id, Some(project)))
}

/// `POST /channels`: creates the channel, adds it to the rules that reach nobody, and says which
/// alerts it gets. With a project, it adds the channel to the rules of this project only.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ChannelProject { project_id } = request.parse()?;
    let (organization_id, project) = organization_of(&user, project_id).await?;
    let form: StoreChannel = request.validate().await?;
    let input = ConfigInput {
        address: form.address,
        url: form.url,
        rotate_secret: form.rotate_secret.unwrap_or_default(),
        bot_token: form.bot_token,
        chat_id: form.chat_id,
        routing_key: form.routing_key,
        region: form.region,
    };

    let created = create_channel(
        organization_id,
        form.channel_type,
        &form.name,
        &input,
        project.as_ref().map(|project| project.id),
    )
    .await?;
    flash_new_secret(&created.saved)?;
    // The page offers the other rules for this channel, see `add_to_rules`.
    inertia::flash("new_channel", created.saved.channel.id)?;
    toast_alerts(
        &created.saved.channel,
        &created.rules,
        "Channel added",
        &format!("Channel added. {}", alerts_of(&created.rules, project.as_ref())),
    )?;

    Ok(Redirect::back())
}

/// `PATCH /channels/{channel}`.
pub async fn update(ManagedChannel { channel, .. }: ManagedChannel, request: Request) -> laravel::Result<Redirect> {
    let form: UpdateChannel = request.validate().await?;
    let input = ConfigInput {
        address: form.address,
        url: form.url,
        rotate_secret: form.rotate_secret.unwrap_or_default(),
        bot_token: form.bot_token,
        chat_id: form.chat_id,
        routing_key: form.routing_key,
        region: form.region,
    };

    let saved = update_channel(channel, &form.name, form.is_active, &input).await?;
    flash_new_secret(&saved)?;
    if saved.leaves_incidents {
        toast("warning", OLD_KEY_INCIDENTS)?;
    } else {
        toast("success", "Channel saved.")?;
    }

    Ok(Redirect::back())
}

/// `POST /channels/{channel}/rules`: adds the channel to each alert rule of the organization.
pub async fn add_to_rules(ManagedChannel { channel, .. }: ManagedChannel) -> laravel::Result<Redirect> {
    let rules = add_to_all_rules(&channel).await?;
    let done = format!("Channel {} saved", channel.name);
    toast_alerts(&channel, &rules, &done, &format!("{done}. {}", alerts_of(&rules, None)))?;

    Ok(Redirect::back())
}

#[derive(Deserialize)]
pub struct ChannelParam {
    channel: i64,
}

/// The channel of the organization of the project, else 404. The current organization of the user can
/// be another one, so `ManagedChannel` does not find this channel.
async fn channel_of(project: &Project, channel_id: i64) -> laravel::Result<NotificationChannel> {
    queries::channels::find_in_organization(project.organization_id, channel_id)
        .await?
        .or_abort(404)
}

/// `POST /projects/{project}/channels/{channel}`: adds a channel of the organization of the project
/// to the rules of the project that reach nobody.
pub async fn use_in_project(
    manager: ProjectManager,
    Params(ChannelParam { channel }): Params<ChannelParam>,
) -> laravel::Result<Redirect> {
    let project = manager.into_project();
    let channel = channel_of(&project, channel).await?;
    let rules = use_channel(&channel, project.id).await?;
    toast_alerts(
        &channel,
        &rules,
        &format!("Channel {} saved", channel.name),
        &sends_to(&project, &channel, &rules),
    )?;

    Ok(Redirect::back())
}

/// `DELETE /channels/{channel}`.
pub async fn destroy(ManagedChannel { channel, .. }: ManagedChannel) -> laravel::Result<Redirect> {
    delete_channel(channel).await?;
    toast("success", "Channel deleted.")?;

    Ok(Redirect::back())
}

/// `POST /channels/{channel}/test`: sends a test notification now, with no queue, and shows the
/// result: delivered, accepted, queued or logged. A failure shows the safe text of the send.
pub async fn test(ManagedChannel { channel, .. }: ManagedChannel) -> laravel::Result<Redirect> {
    send_test(channel).await
}

/// `POST /projects/{project}/channels/{channel}/test`: the test of the setup guide.
pub async fn test_in_project(
    manager: ProjectManager,
    Params(ChannelParam { channel }): Params<ChannelParam>,
) -> laravel::Result<Redirect> {
    send_test(channel_of(&manager.into_project(), channel).await?).await
}

async fn send_test(mut channel: NotificationChannel) -> laravel::Result<Redirect> {
    let message = AlertMessage::test(&channel);

    if let Err(ChannelSendFailed { message, .. }) = deliver::deliver(&mut channel, &message).await? {
        tracing::warn!(channel_id = channel.id, error = %message, "The test notification of a channel failed.");
        toast("error", &message)?;

        return Ok(Redirect::back());
    }

    match (
        ChannelType::parse(&channel.channel_type),
        mail_health::local_transport(),
    ) {
        (Some(ChannelType::Email), Some(_)) => {
            toast("warning", &format!("Test email logged, not sent. {EMAIL_FIX}"))?;
        }
        (Some(ChannelType::Email), None) => {
            toast(
                "success",
                &format!("Test email queued. The mail server accepted it for {}.", channel.name),
            )?;
        }
        (Some(ChannelType::PagerDuty), _) => toast(
            "success",
            &format!(
                "PagerDuty accepted the test of {} and closes the test incident.",
                channel.name
            ),
        )?,
        // A workflow answers before it posts the card, so a success does not prove that the message is
        // in the chat.
        (Some(ChannelType::Teams), _) => toast(
            "info",
            &format!(
                "Microsoft Teams accepted the test for {}, but it does not tell if it posted the message. Look for \
                 the message in Teams. If it is not there, open the run history of the workflow.",
                channel.name
            ),
        )?,
        _ => toast("success", &format!("Test notification delivered to {}.", channel.name))?,
    }

    Ok(Redirect::back())
}

/// Says which alerts the channel gets now. A channel that cannot deliver gets none, so the warning
/// says only what was `done`, and why.
fn toast_alerts(channel: &NotificationChannel, rules: &ChannelRules, done: &str, alerts: &str) -> laravel::Result<()> {
    if rules.delivers {
        return toast("success", alerts);
    }

    let cause = if channel.is_active {
        format!(": this server does not send email. {EMAIL_FIX}")
    } else {
        " while it is paused.".to_owned()
    };

    toast("warning", &format!("{done}, but it gets no alerts{cause}"))
}

/// Which alerts a channel that can deliver gets, after it joined some rules of the project, or of the
/// organization when there is no project.
fn alerts_of(
    ChannelRules {
        added, kept, others, ..
    }: &ChannelRules,
    project: Option<&Project>,
) -> String {
    match (added.len() + kept, others) {
        (0, 0) => {
            return match project {
                Some(project) => format!("{} has no alert rule, so it gets no alerts.", project.name),
                None => "No project has an alert rule, so it gets no alerts.".to_owned(),
            };
        }
        (0, _) => {
            let of_project = project.map_or_else(String::new, |project| format!(" of {}", project.name));

            return format!("It gets no alerts yet, because each alert rule{of_project} has a channel.");
        }
        (_, 0) => {
            let scope = project.map_or("all projects", |project| project.name.as_str());

            return format!("It gets the alerts of {scope}.");
        }
        _ => {}
    }

    let names = names_of(added, |rule| format!("{} ({})", rule.name, rule.project_name));

    format!("It gets the alerts of these rules: {names}.")
}

/// Which alerts the project sends to a channel that can deliver, after the channel joined its silent
/// rules.
fn sends_to(
    project: &Project,
    channel: &NotificationChannel,
    ChannelRules {
        added, kept, others, ..
    }: &ChannelRules,
) -> String {
    let (project, channel) = (&project.name, &channel.name);

    match (added.len(), kept, others) {
        (0, 0, 0) => format!("{project} has no alert rule, so it sends no alerts."),
        (0, 0, _) => format!("{project} sends no alerts to {channel}, because each alert rule has a channel."),
        (_, _, 0) => format!("{project} now sends its alerts to {channel}."),
        (0, kept, _) => {
            let rules = if *kept == 1 { "rule" } else { "rules" };

            format!("{channel} already gets the alerts of {kept} alert {rules} of {project}.")
        }
        _ => {
            let names = names_of(added, |rule| rule.name.clone());

            format!("{project} now sends the alerts of these rules to {channel}: {names}.")
        }
    }
}

/// The names of the first rules, and the number of the others.
fn names_of(rules: &[OrganizationRule], name: impl Fn(&OrganizationRule) -> String) -> String {
    let names: Vec<String> = rules.iter().take(NAMED_RULES).map(name).collect();
    let more = match rules.len().saturating_sub(NAMED_RULES) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };

    format!("{}{more}", names.join(", "))
}

fn toast(kind: &str, message: &str) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": kind, "message": message }))
}

/// The page never gets a stored secret back, so a new signing secret shows one time, in the flash.
fn flash_new_secret(saved: &SavedChannel) -> laravel::Result<()> {
    match &saved.new_secret {
        Some(secret) => inertia::flash("channel_secret", secret),
        None => Ok(()),
    }
}
