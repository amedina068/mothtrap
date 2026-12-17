//! Creates and saves the notification channels of an organization. The channel type makes the
//! config: see `alerts::senders`.

use laravel::model::{create, update};
use serde_json::Value;

use crate::alerts::senders::{ChannelType, ConfigInput};
use crate::models::{NotificationChannel, OrganizationId};

/// The result of a save. `new_secret` holds a webhook signing secret that the save made, so the
/// page can show it one time.
pub struct SavedChannel {
    pub channel: NotificationChannel,
    pub new_secret: Option<String>,
}

pub async fn create_channel(
    organization_id: OrganizationId,
    channel_type: ChannelType,
    name: &str,
    input: &ConfigInput,
) -> laravel::Result<SavedChannel> {
    let config = channel_type.config(input, None)?;
    let new_secret = new_secret(&config, None);

    let channel = create!(NotificationChannel {
        organization_id,
        channel_type: channel_type.as_str(),
        name: name.trim(),
        config: Value::Object(config),
        is_active: true,
    })
    .await?;

    Ok(SavedChannel { channel, new_secret })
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

    Ok(SavedChannel { channel, new_secret })
}

/// The signing secret of the config when it differs from the stored one.
fn new_secret(config: &serde_json::Map<String, Value>, previous: Option<&Value>) -> Option<String> {
    let secret = config.get("secret").and_then(Value::as_str)?;
    let old = previous
        .and_then(|previous| previous.get("secret"))
        .and_then(Value::as_str);

    (Some(secret) != old).then(|| secret.to_owned())
}

/// Deletes a channel. Its rule links go with it (the foreign key cascades).
pub async fn delete_channel(channel: NotificationChannel) -> laravel::Result<()> {
    channel.delete().await?;

    Ok(())
}
