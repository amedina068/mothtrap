//! The generic webhook: the full message as JSON, with an HMAC-SHA256 signature. The headers are
//! `X-Mothtrap-Event`, `X-Mothtrap-Delivery`, `X-Mothtrap-Timestamp` and `X-Mothtrap-Signature`
//! (see `alerts::signature`). Until v1.0.0, each request also has the same values in the headers
//! of v0.4.0: `X-Rustybar-Event`, `X-Rustybar-Delivery`, `X-Rustybar-Timestamp` and
//! `X-Rustybar-Signature`. Thus a receiver of v0.4.0 keeps working.
//!
//! The config key `secret` is the signing secret. Mothtrap makes it on the first save and on
//! `rotate_secret`. The channel page shows a new secret one time.

use serde_json::{Map, Value, json};

use super::{ChannelType, ConfigInput, SendError, config_text, url};
use crate::alerts::message::{AlertMessage, KIND_HELD, RULE_ID};
use crate::alerts::{json, signature};
use crate::models::NotificationChannel;

pub const USER_AGENT: &str = "mothtrap-webhook/1.0";

/// The prefix of the webhook headers, and the prefix of v0.4.0 that each request also sends
/// until v1.0.0.
pub const HEADER_PREFIXES: [&str; 2] = ["X-Mothtrap-", "X-Rustybar-"];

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

/// The body: the message as PHP JSON. The id of the rule is not a part of the body.
pub fn body(message: &AlertMessage) -> serde_json::Result<String> {
    if message.kind != KIND_HELD {
        return json::encode(message);
    }

    let mut message = message.clone();
    if let Value::Object(data) = &mut message.data {
        data.remove(RULE_ID);
    }

    json::encode(&message)
}

/// The headers of a body, signed at `timestamp` (Unix seconds).
pub fn headers(message: &AlertMessage, body: &str, secret: &str, timestamp: i64) -> Vec<(String, String)> {
    let timestamp = timestamp.to_string();
    let signature = signature::sign(&timestamp, body, secret);
    let mut headers = vec![("User-Agent".to_owned(), USER_AGENT.to_owned())];

    for prefix in HEADER_PREFIXES {
        headers.push((format!("{prefix}Event"), message.kind.clone()));
        headers.push((format!("{prefix}Delivery"), message.delivery_id.clone()));
        headers.push((format!("{prefix}Timestamp"), timestamp.clone()));
        headers.push((format!("{prefix}Signature"), signature.clone()));
    }

    headers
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
