//! The channel types. Each type owns its validation, its stored config, its form fields and
//! its send. To add a type, add a variant to [`ChannelType`] and a module here.
//!
//! The chat types, PagerDuty and the generic webhook type post JSON to a URL. They send only
//! through [`url::post_checked`], which checks the URL again and pins the connection (see
//! `alerts::webhook_url`). A test in `tests/alerts/architecture.rs` keeps it that way.

pub mod discord;
pub mod email;
pub mod google_chat;
pub mod pagerduty;
pub mod slack;
pub mod teams;
pub mod telegram;
pub mod url;
pub mod webhook;

use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::alerts::message::AlertMessage;
use crate::alerts::webhook_http::HttpFailure;
use crate::alerts::webhook_url::Refused;
use crate::mail::failure::MailFailure;
use crate::models::NotificationChannel;

/// The fix of the mail warnings: the banner and the result of an email test.
pub const EMAIL_FIX: &str = crate::services::mail_health::FIX;

/// The value of `notification_channels.type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChannelType {
    Email,
    Slack,
    Teams,
    GoogleChat,
    Discord,
    Telegram,
    #[serde(rename = "pagerduty")]
    PagerDuty,
    Webhook,
}

impl ChannelType {
    /// The types in the order of the buttons of the form.
    pub const ALL: [Self; 8] = [
        Self::Email,
        Self::Slack,
        Self::Teams,
        Self::GoogleChat,
        Self::Discord,
        Self::Telegram,
        Self::PagerDuty,
        Self::Webhook,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Slack => "slack",
            Self::Teams => "teams",
            Self::GoogleChat => "google_chat",
            Self::Discord => "discord",
            Self::Telegram => "telegram",
            Self::PagerDuty => "pagerduty",
            Self::Webhook => "webhook",
        }
    }

    /// Whether the form of the type has a URL field. Telegram and PagerDuty have a fixed
    /// host, so their forms have no URL.
    pub fn uses_url(self) -> bool {
        matches!(
            self,
            Self::Slack | Self::Teams | Self::GoogleChat | Self::Discord | Self::Webhook
        )
    }

    /// The name of the destination in an error text.
    pub fn destination(self) -> &'static str {
        match self {
            Self::Slack => "Slack",
            Self::Teams => "Microsoft Teams",
            Self::GoogleChat => "Google Chat",
            Self::Discord => "Discord",
            Self::Telegram => "Telegram",
            Self::PagerDuty => "PagerDuty",
            _ => "The webhook",
        }
    }

    /// What a person can do after the destination refused a message with this 4xx status.
    pub fn refusal_fix(self, status: u16) -> &'static str {
        match self {
            Self::Teams => teams::refusal_fix(status),
            _ => "Check the webhook URL.",
        }
    }

    /// The inputs of the form.
    pub fn fields(self) -> Value {
        match self {
            Self::Email => email::fields(),
            Self::Telegram => telegram::fields(),
            Self::PagerDuty => pagerduty::fields(),
            _ => url::fields(),
        }
    }

    /// The destination for the pages, the REST API and the MCP tools, with no secret part. Of a
    /// URL, only the scheme and the host show, because each part of a path can be a secret.
    pub fn target(self, config: &Value) -> String {
        match self {
            Self::Email => email::address(config).to_owned(),
            Self::Telegram => telegram::target(config),
            Self::PagerDuty => pagerduty::target(config),
            _ => url::target(config),
        }
    }

    /// The values of the edit form. A secret field has a null value and a `set` flag.
    pub fn editable(self, config: &Value) -> Value {
        match self {
            Self::Email => email::editable(config),
            Self::Telegram => telegram::editable(config),
            Self::PagerDuty => pagerduty::editable(config),
            Self::Webhook => webhook::editable(config),
            _ => url::editable(config),
        }
    }

    /// The config to store, from the form input. On an update, an empty secret field keeps the
    /// stored value.
    pub fn config(self, input: &ConfigInput, stored: Option<&Value>) -> laravel::Result<Map<String, Value>> {
        match self {
            Self::Email => Ok(email::config(input)),
            Self::Telegram => Ok(telegram::config(input, stored)),
            Self::PagerDuty => Ok(pagerduty::config(input, stored)),
            Self::Webhook => webhook::config(input, stored),
            _ => Ok(url::config(input, stored)),
        }
    }

    /// A warning about the setup of this type, or `None` when the setup is good.
    pub fn health(self) -> Option<String> {
        match self {
            Self::Email => crate::services::mail_health::message(),
            _ => None,
        }
    }

    /// Sends the message to the channel.
    pub async fn send(self, channel: &NotificationChannel, message: &AlertMessage) -> Result<Delivery, SendError> {
        let sent = match self {
            Self::Email => email::send(channel, message).await,
            Self::Slack => url::send_json(self, channel, &slack::payload(message), Vec::new()).await,
            Self::Teams => url::send_json(self, channel, &teams::payload(message), Vec::new()).await,
            Self::GoogleChat => url::send_json(self, channel, &google_chat::payload(message), Vec::new()).await,
            Self::Discord => url::send_json(self, channel, &discord::payload(message), Vec::new()).await,
            Self::Telegram => telegram::send(channel, message).await,
            Self::PagerDuty => return pagerduty::send(channel, message).await,
            Self::Webhook => webhook::send(channel, message).await,
        };

        sent.map(|()| Delivery::Sent)
    }
}

/// What a send with no error did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The destination took the message.
    Sent,
    /// Nothing went out, because a person took care of the issue before the send.
    NotNeeded,
}

/// The form values of a channel type.
#[derive(Debug, Clone, Default)]
pub struct ConfigInput {
    pub address: Option<String>,
    pub url: Option<String>,
    pub rotate_secret: bool,
    pub bot_token: Option<String>,
    pub chat_id: Option<String>,
    pub routing_key: Option<String>,
    pub region: Option<String>,
}

/// Why a send failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The URL failed the SSRF check at send time.
    Refused(Refused),
    /// The destination answered with an error, or did not answer.
    Http(HttpFailure),
    /// The mail service did not take the email.
    Mail(MailFailure),
    /// The Telegram Bot API refused the message, or did not answer.
    Telegram(telegram::Failure),
    /// The Events API of PagerDuty refused the event, or did not answer.
    PagerDuty(pagerduty::Failure),
    /// Any other failure, with a short name of its kind.
    Other(String),
}

impl SendError {
    /// Whether another try cannot succeed, for example a mail service that needs other settings, or
    /// a Telegram bot that the user blocked.
    pub fn is_permanent(&self) -> bool {
        match self {
            Self::Mail(failure) => failure.permanent,
            Self::Telegram(failure) => failure.is_permanent(),
            Self::PagerDuty(failure) => failure.is_permanent(),
            _ => false,
        }
    }

    /// The wait in seconds that the destination asked for, for example `retry_after` of Telegram.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            Self::Telegram(failure) => failure.retry_after(),
            Self::PagerDuty(failure) => failure.retry_after(),
            _ => None,
        }
    }
}

/// The form inputs of each type, keyed by type, in the order of the buttons.
pub fn all_fields() -> Value {
    let fields: Map<String, Value> = ChannelType::ALL
        .into_iter()
        .map(|kind| (kind.as_str().to_owned(), kind.fields()))
        .collect();

    Value::Object(fields)
}

/// The type names, in the order of the buttons.
pub fn types() -> Vec<&'static str> {
    ChannelType::ALL.into_iter().map(ChannelType::as_str).collect()
}

/// A text value of a stored config.
pub fn config_text<'a>(config: &'a Value, key: &str) -> &'a str {
    config.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// One form input.
pub(crate) fn field(name: &str, label: &str, input: &str, secret: bool, placeholder: Option<&str>) -> Value {
    json!({ "name": name, "label": label, "input": input, "secret": secret, "placeholder": placeholder })
}
