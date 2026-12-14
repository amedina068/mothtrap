//! The generic webhook: the full message as JSON, with an HMAC-SHA256 signature. The headers are
//! `X-Rustybar-Event`, `X-Rustybar-Delivery`, `X-Rustybar-Timestamp` and `X-Rustybar-Signature`
//! (see `alerts::signature`).
//!
//! The config key `secret` is the signing secret. rustybar makes it on the first save and on
//! `rotate_secret`. The channel page shows a new secret one time.

use serde_json::{Map, Value, json};

use super::{ChannelType, ConfigInput, SendError, config_text, url};
use crate::alerts::message::AlertMessage;
use crate::alerts::{json, signature};
use crate::models::NotificationChannel;

pub const USER_AGENT: &str = "rustybar-webhook/1.0";

pub fn config(input: &ConfigInput, stored: Option<&Value>) -> laravel::Result<Map<String, Value>> {
    let mut config = url::config(input, stored);
    let secret = stored.map(|stored| config_text(stored, "secret")).unwrap_or_default();
    let secret = if input.rotate_secret || secret.is_empty() {
        new_secret()
    } else {
        secret.to_owned()
    };

    config.insert("secret".to_owned(), Value::String(secret));

    Ok(config)
}

/// `whsec_` and 40 random letters and digits.
pub fn new_secret() -> String {
    format!("whsec_{}", laravel::str::random(40))
}

pub fn editable(config: &Value) -> Value {
    let mut editable = url::editable(config);
    editable["secret"] = json!({ "value": null, "set": !config_text(config, "secret").is_empty() });

    editable
}

/// The body: the message as PHP JSON.
pub fn body(message: &AlertMessage) -> serde_json::Result<String> {
    json::encode(message)
}

/// The headers of a body, signed at `timestamp` (Unix seconds).
pub fn headers(message: &AlertMessage, body: &str, secret: &str, timestamp: i64) -> Vec<(String, String)> {
    let timestamp = timestamp.to_string();

    vec![
        ("User-Agent".to_owned(), USER_AGENT.to_owned()),
        ("X-Rustybar-Event".to_owned(), message.kind.clone()),
        ("X-Rustybar-Delivery".to_owned(), message.delivery_id.clone()),
        ("X-Rustybar-Timestamp".to_owned(), timestamp.clone()),
        (signature::HEADER.to_owned(), signature::sign(&timestamp, body, secret)),
    ]
}

pub async fn send(channel: &NotificationChannel, message: &AlertMessage) -> Result<(), SendError> {
    let body = body(message).map_err(|_| SendError::Other("JsonException".to_owned()))?;
    let secret = config_text(&channel.config, "secret").to_owned();
    let timestamp = laravel::now().timestamp().as_second();

    url::send_body(ChannelType::Webhook, channel, body, |body| {
        headers(message, body, &secret, timestamp)
    })
    .await
}
