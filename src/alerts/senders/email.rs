//! Sends the alert to the address of the channel with the mailer of the instance (`MAIL_MAILER`).

use laravel::mail;
use serde_json::{Map, Value, json};

use super::{ConfigInput, SendError, config_text, field};
use crate::alerts::message::AlertMessage;
use crate::mail::alert_mail::AlertMail;
use crate::mail::smtp::MailFailure;
use crate::models::NotificationChannel;

pub fn fields() -> Value {
    json!([field(
        "address",
        "Email address",
        "email",
        false,
        Some("alerts@example.com")
    )])
}

pub fn address(config: &Value) -> &str {
    config_text(config, "address")
}

pub fn config(input: &ConfigInput) -> Map<String, Value> {
    let address = input.address.as_deref().unwrap_or_default().trim().to_lowercase();
    let mut config = Map::new();
    config.insert("address".to_owned(), Value::String(address));

    config
}

pub fn editable(config: &Value) -> Value {
    let address = address(config);

    json!({ "address": { "value": address, "set": !address.is_empty() } })
}

pub async fn send(channel: &NotificationChannel, message: &AlertMessage) -> Result<(), SendError> {
    let address = address(&channel.config).to_owned();

    mail::to(address)
        .send(AlertMail::new(message.clone()))
        .await
        .map(|_| ())
        .map_err(|error| {
            let failure = MailFailure::from_error(&error);
            // The kind only: the text of a mailer error can hold the reply of the server.
            tracing::warn!(
                channel = channel.id,
                code = failure.code,
                permanent = failure.permanent,
                "The alert email was not sent."
            );

            SendError::Mail(failure)
        })
}
