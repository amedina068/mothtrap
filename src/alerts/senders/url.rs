//! The shared parts of the types that post JSON to the URL of the channel: Slack, Discord and the
//! generic webhook. The URL holds a token, so it is a secret: the edit form never gets it back.

use serde_json::{Map, Value, json};

use super::{ChannelType, ConfigInput, SendError, config_text, field};
use crate::alerts::json;
use crate::alerts::webhook_http::{WebhookHttp, WebhookRequest};
use crate::alerts::webhook_url;
use crate::models::NotificationChannel;

/// The longest URL that the form accepts.
pub const MAX_URL_LENGTH: usize = 2000;

pub fn fields() -> Value {
    json!([field("url", "Webhook URL", "url", true, None)])
}

pub fn stored_url(config: &Value) -> &str {
    config_text(config, "url")
}

pub fn config(input: &ConfigInput, stored: Option<&Value>) -> Map<String, Value> {
    let url = input.url.as_deref().map(str::trim).unwrap_or_default();
    let url = if url.is_empty() {
        stored.map(stored_url).unwrap_or_default()
    } else {
        url
    };

    let mut config = Map::new();
    config.insert("url".to_owned(), Value::String(url.to_owned()));

    config
}

pub fn editable(config: &Value) -> Value {
    json!({ "url": { "value": null, "set": !stored_url(config).is_empty() } })
}

/// The masked stored URL, see [`mask`].
pub fn target(config: &Value) -> String {
    mask(stored_url(config))
}

/// The scheme, the host and the path with `…` for the last path segment. The token of a Slack or
/// Discord URL is the last segment, so no part of it shows. The query is never shown.
pub fn mask(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let path_and_more = &rest[authority_end..];
    let path_end = path_and_more.find(['?', '#']).unwrap_or(path_and_more.len());
    let path = path_and_more[..path_end].trim_end_matches('/');
    let path = match path.rfind('/') {
        Some(slash) if !path.is_empty() => format!("{}/…", &path[..slash]),
        _ if path.is_empty() => String::new(),
        _ => "/…".to_owned(),
    };

    format!("{scheme}://{authority}{path}")
}

/// Posts the payload to the stored URL. This is the only path to the network for a URL type. It
/// checks the URL again, because the DNS answer can change after the save, and pins the
/// connection to the checked addresses.
pub async fn send_json(
    channel_type: ChannelType,
    channel: &NotificationChannel,
    payload: &impl serde::Serialize,
    headers: Vec<(String, String)>,
) -> Result<(), SendError> {
    let body = json::encode(payload).map_err(|_| SendError::Other("JsonException".to_owned()))?;

    send_body(channel_type, channel, body, |_| headers).await
}

/// Like [`send_json`], for a body that the caller encoded. `headers` gets the body, for a
/// signature.
pub async fn send_body(
    channel_type: ChannelType,
    channel: &NotificationChannel,
    body: String,
    headers: impl FnOnce(&str) -> Vec<(String, String)>,
) -> Result<(), SendError> {
    let url = stored_url(&channel.config);
    let checked = webhook_url::inspect(channel_type, url)
        .await
        .map_err(|error| {
            tracing::warn!(
                channel = channel.id,
                error = %format_args!("{error:#}"),
                "The URL check of a send failed."
            );

            SendError::Other("DnsError".to_owned())
        })?
        .map_err(SendError::Refused)?;

    let http = laravel::resolve::<WebhookHttp>().await.map_err(|error| {
        tracing::warn!(
            channel = channel.id,
            error = %format_args!("{error:#}"),
            "The webhook client is not available."
        );

        SendError::Other("ContainerError".to_owned())
    })?;

    http.post(WebhookRequest {
        url: checked.url,
        pin: checked.pin,
        headers: headers(&body),
        body,
    })
    .await
    .map_err(SendError::Http)
}
