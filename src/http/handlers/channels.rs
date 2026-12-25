//! The notification channels of the organization. The alert rules of each project send to them.
//! Admins and owners change them. Every member reads the list, with a masked target and no
//! stored secret.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Rules, ValidatesRequest};
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::notification_channels::{
    ChannelRules, SavedChannel, add_to_all_rules, create_channel, delete_channel, update_channel,
};
use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::alerts::message::AlertMessage;
use crate::alerts::rules;
use crate::alerts::senders::{self, ChannelType, ConfigInput, EMAIL_FIX};
use crate::http::access::{ManagedChannel, NotAuthorized, OrganizationManager};
use crate::models::{ProjectId, Role};
use crate::queries;
use crate::queries::alert_rules::OrganizationRule;
use crate::services::current_organization::Membership;
use crate::services::mail_health;
use crate::support::utc;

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
    /// The rules of the organization that do not send to the channel.
    other_rules_count: i64,
}

/// `GET /channels`.
pub async fn index(membership: Membership) -> laravel::Result<Page> {
    let can_manage = membership.has_role(Role::Admin);
    let channels = queries::channels::for_organization(membership.organization.id).await?;
    let counts = queries::channels::rule_counts(channels.iter().map(|channel| channel.id).collect()).await?;
    let all_rules = queries::alert_rules::count_in_organization(membership.organization.id).await?;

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

/// The form of a new channel. The `OrganizationManager` argument of `store` checks the role.
#[laravel::input]
pub struct StoreChannel {
    #[serde(rename = "type")]
    #[validate(required)]
    channel_type: ChannelType,
    #[validate(required, max_length(255))]
    name: String,
    /// The setup guide sends its project, so each rule of the project gets the channel.
    project_id: Option<i64>,
    is_active: Option<bool>,
    address: Option<String>,
    url: Option<String>,
    rotate_secret: Option<bool>,
    bot_token: Option<String>,
    chat_id: Option<String>,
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

/// `POST /channels`: creates the channel, adds it to the rules with no channel, and says which
/// alerts it gets. A role below admin gets the 403 "This action is unauthorized.", as the form check
/// of the PHP app answered.
pub async fn store(
    membership: OrganizationManager<NotAuthorized>,
    Valid(form): Valid<StoreChannel>,
) -> laravel::Result<Redirect> {
    let channel_type = form.channel_type;
    let input = ConfigInput {
        address: form.address,
        url: form.url,
        rotate_secret: form.rotate_secret.unwrap_or_default(),
        bot_token: form.bot_token,
        chat_id: form.chat_id,
    };

    let project = form.project_id.map(ProjectId::new);
    let created = create_channel(membership.organization.id, channel_type, &form.name, &input, project).await?;
    flash_new_secret(&created.saved)?;
    // The page offers the other rules for this channel, see `add_to_rules`.
    inertia::flash("new_channel", created.saved.channel.id)?;

    if channel_type == ChannelType::Email && !mail_health::sends() {
        toast(
            "warning",
            &format!("Channel added, but it gets no alerts: this server does not send email. {EMAIL_FIX}"),
        )?;
    } else {
        toast("success", &format!("Channel added. {}", alerts_of(&created.rules)))?;
    }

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
    };

    let saved = update_channel(channel, &form.name, form.is_active, &input).await?;
    flash_new_secret(&saved)?;
    toast("success", "Channel saved.")?;

    Ok(Redirect::back())
}

/// `POST /channels/{channel}/rules`: adds the channel to each alert rule of the organization.
pub async fn add_to_rules(ManagedChannel { channel, .. }: ManagedChannel) -> laravel::Result<Redirect> {
    let rules = add_to_all_rules(&channel).await?;
    toast(
        "success",
        &format!("Channel {} saved. {}", channel.name, alerts_of(&rules)),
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
/// result: delivered, queued or logged. A failure shows the safe text of the send.
pub async fn test(ManagedChannel { mut channel, .. }: ManagedChannel) -> laravel::Result<Redirect> {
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
        (Some(ChannelType::Email), Some(transport)) if transport == "log" => {
            toast("warning", &format!("Test email logged, not sent. {EMAIL_FIX}"))?;
        }
        (Some(ChannelType::Email), Some(_)) => {
            toast("warning", &format!("Test email kept in memory, not sent. {EMAIL_FIX}"))?;
        }
        (Some(ChannelType::Email), None) => {
            toast(
                "success",
                &format!("Test email queued. The mail server accepted it for {}.", channel.name),
            )?;
        }
        _ => toast("success", &format!("Test notification delivered to {}.", channel.name))?,
    }

    Ok(Redirect::back())
}

/// Which alerts a channel gets, after it joined some rules.
fn alerts_of(ChannelRules { added, kept, others }: &ChannelRules) -> String {
    match (added.len() + kept, others) {
        (0, 0) => return "No project has an alert rule, so it gets no alerts.".to_owned(),
        (0, _) => return "It gets no alerts yet, because each alert rule has a channel.".to_owned(),
        (_, 0) => return "It gets the alerts of all projects.".to_owned(),
        _ => {}
    }

    let names: Vec<String> = added
        .iter()
        .take(NAMED_RULES)
        .map(|OrganizationRule { name, project_name, .. }| format!("{name} ({project_name})"))
        .collect();
    let more = match added.len().saturating_sub(NAMED_RULES) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };

    format!("It gets the alerts of these rules: {}{more}.", names.join(", "))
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
