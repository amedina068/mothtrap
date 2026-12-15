//! The notification channels of the organization. The alert rules of each project send to them.
//! Admins and owners change them. Every member reads the list, with a masked target and no
//! stored secret.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Rules, ValidatesRequest};
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::notification_channels::{SavedChannel, create_channel, update_channel};
use crate::alerts::deliver::{self, ChannelSendFailed};
use crate::alerts::message::{AlertMessage, time};
use crate::alerts::rules;
use crate::alerts::senders::{self, ChannelType, ConfigInput, EMAIL_FIX};
use crate::models::{NotificationChannel, Role, User};
use crate::services::current_organization::{self, Membership};
use crate::services::mail_health;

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
}

#[derive(db::FromRow)]
struct RuleCount {
    notification_channel_id: i64,
    rules: i64,
}

/// `GET /channels`.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let membership = current_organization::for_user_or_fail(&user).await?;
    let can_manage = membership.has_role(Role::Admin);
    let channels = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(membership.organization.id))
        .order_by(NotificationChannel::name.asc())
        .get()
        .await?;
    let counts = rule_counts(&channels).await?;

    let rows: Vec<ChannelRow> = channels
        .into_iter()
        .map(|channel| {
            let channel_type = ChannelType::parse(&channel.channel_type);

            ChannelRow {
                id: channel.id,
                target: channel_type
                    .map(|kind| kind.target(&channel.config))
                    .unwrap_or_default(),
                editable: channel_type
                    .filter(|_| can_manage)
                    .map(|kind| kind.editable(&channel.config)),
                rules_count: counts.get(&channel.id).copied().unwrap_or_default(),
                channel_type: channel.channel_type,
                name: channel.name,
                is_active: channel.is_active,
                last_error: channel.last_error,
                last_error_at: channel.last_error_at.map(time),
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

async fn rule_counts(channels: &[NotificationChannel]) -> laravel::Result<HashMap<i64, i64>> {
    let ids: Vec<i64> = channels.iter().map(|channel| channel.id).collect();

    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let counts = db::query!(
        "SELECT notification_channel_id, COUNT(*) AS rules FROM alert_rule_channel \
         WHERE notification_channel_id IN ({...ids}) GROUP BY notification_channel_id"
    )
    .select_as::<RuleCount>()
    .await?;

    Ok(counts
        .into_iter()
        .map(|count| (count.notification_channel_id, count.rules))
        .collect())
}

/// The form of a new channel.
#[laravel::input]
pub struct StoreChannel {
    #[serde(rename = "type")]
    #[validate(required, one_of("email", "slack", "discord", "webhook"))]
    channel_type: String,
    #[validate(required, max_length(255))]
    name: String,
    is_active: Option<bool>,
    address: Option<String>,
    url: Option<String>,
    rotate_secret: Option<bool>,
}

impl ValidatesRequest for StoreChannel {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        can_manage(request).await
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(match ChannelType::parse(&self.channel_type) {
            Some(channel_type) => rules::for_type(rules, channel_type, None),
            None => rules,
        })
    }
}

/// The form of a saved channel. The type cannot change.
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
}

impl ValidatesRequest for UpdateChannel {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        can_manage(request).await
    }

    async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let channel = owned_channel(request).await?;

        Ok(match ChannelType::parse(&channel.channel_type) {
            Some(channel_type) => rules::for_type(rules, channel_type, Some(&channel.config)),
            None => rules,
        })
    }
}

/// `POST /channels`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreChannel>,
) -> laravel::Result<Redirect> {
    let membership = manager(&user).await?;
    let channel_type = ChannelType::parse(&form.channel_type).or_abort(422)?;
    let input = ConfigInput {
        address: form.address,
        url: form.url,
        rotate_secret: form.rotate_secret.unwrap_or_default(),
    };

    let saved = create_channel(membership.organization.id, channel_type, &form.name, &input).await?;
    flash_new_secret(&saved)?;
    toast("success", "Channel created. Send a test notification to check it.")?;

    Ok(Redirect::back())
}

/// `PATCH /channels/{channel}`.
pub async fn update(request: Request) -> laravel::Result<Redirect> {
    authorize_manage(&request).await?;
    let channel = owned_channel(&request).await?;
    let form: UpdateChannel = request.validate().await?;
    let input = ConfigInput {
        address: form.address,
        url: form.url,
        rotate_secret: form.rotate_secret.unwrap_or_default(),
    };

    let saved = update_channel(channel, &form.name, form.is_active, &input).await?;
    flash_new_secret(&saved)?;
    toast("success", "Channel saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /channels/{channel}`.
pub async fn destroy(request: Request) -> laravel::Result<Redirect> {
    authorize_manage(&request).await?;
    let channel = owned_channel(&request).await?;

    channel.delete().await?;
    toast("success", "Channel deleted.")?;

    Ok(Redirect::back())
}

/// `POST /channels/{channel}/test`: sends a test notification now, with no queue, and shows the
/// result: delivered, queued or logged. A failure shows the safe text of the send.
pub async fn test(request: Request) -> laravel::Result<Redirect> {
    authorize_manage(&request).await?;
    let mut channel = owned_channel(&request).await?;
    let message = AlertMessage::test(&channel);

    if let Err(ChannelSendFailed { message, .. }) = deliver::deliver(&mut channel, &message).await? {
        tracing::warn!(channel_id = channel.id, "The test notification of a channel failed.");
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

async fn manager(user: &User) -> laravel::Result<Membership> {
    let membership = current_organization::for_user_or_fail(user).await?;

    if !membership.has_role(Role::Admin) {
        return Err(laravel::abort(403));
    }

    Ok(membership)
}

async fn can_manage(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };

    Ok(current_organization::for_user_or_fail(&user)
        .await?
        .has_role(Role::Admin))
}

async fn authorize_manage(request: &Request) -> laravel::Result<()> {
    if can_manage(request).await? {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

/// The channel of the route. A channel of another organization answers 404, the same as a channel
/// that does not exist.
async fn owned_channel(request: &Request) -> laravel::Result<NotificationChannel> {
    let user = request.user::<User>().await?.or_abort(401)?;
    let membership = current_organization::for_user_or_fail(&user).await?;
    let id: i64 = request.route_as("channel").map_err(|_| laravel::abort(404))?;
    let channel = NotificationChannel::find(id).await?.or_abort(404)?;

    if channel.organization_id != membership.organization.id {
        return Err(laravel::abort(404));
    }

    Ok(channel)
}
