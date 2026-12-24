//! Telegram: a bot posts the alert to a chat with the `sendMessage` method of the Bot API.
//!
//! The config holds `bot_token` (from `@BotFather`) and `chat_id`. The bot token is a secret, the
//! same as a Slack URL: the edit form never gets it back, and no prop, log line or error text
//! shows it. The URL `https://api.telegram.org/bot<token>/sendMessage` holds the token, so the
//! send goes through `url::post_checked`, which never logs the URL.
//!
//! The text uses the HTML parse mode. The event text comes from the monitored app, so each value
//! escapes `&`, `<` and `>`. The only tags are the `<b>` and `<code>` tags of the message. Each
//! value is cut before the escape, so a cut never breaks an entity. The limits of the parts keep
//! the whole text under the 4096 characters of the Bot API.

use serde_json::{Map, Value, json};

use super::{ChannelType, ConfigInput, SendError, config_text, field, url};
use crate::alerts::message::AlertMessage;
use crate::alerts::webhook_http::{FailedPost, HttpFailure};
use crate::alerts::{json, text};
use crate::models::NotificationChannel;

/// The host of the Bot API.
pub const API_HOST: &str = "api.telegram.org";

/// The most characters of a message, after the Bot API parses the entities. Telegram counts
/// UTF-16 units, so the cuts here count UTF-16 units too.
pub const MAX_TEXT_LENGTH: usize = 4096;

/// The longest bot token that the form accepts.
pub const MAX_TOKEN_LENGTH: usize = 200;

/// The longest chat ID that the form accepts: `@` and 32 characters.
pub const MAX_CHAT_ID_LENGTH: usize = 33;

/// The most UTF-16 units of each part. The sum, with the labels and the line breaks, is less
/// than [`MAX_TEXT_LENGTH`]. The culprit, the environment, the release and the rule can be long.
/// The level and the count of the events have less than 40 units with their labels:
/// 256 + 512 + 4 × (13 + 400) + 2 × 40 + 21 + 512 + 12 = 3045. The message of the held alerts has
/// the rule and 5 issues in place of the facts, with at most 10 + 123 + 300 + 2 units for each issue:
/// 256 + 512 + 413 + 5 × 435 + 21 + 512 + 12 = 3901.
const HEADLINE_LENGTH: usize = 256;
const SUMMARY_LENGTH: usize = 512;
const FACT_LENGTH: usize = 400;
const URL_LENGTH: usize = 512;
const ISSUE_URL_LENGTH: usize = 300;

/// The longest wait of a rate limit that a job obeys, in seconds.
const MAX_RETRY_AFTER: u64 = 3600;

pub fn fields() -> Value {
    json!([
        field(
            "bot_token",
            "Bot token",
            "text",
            true,
            Some("123456789:ABCdefGHIjklMNOpqrSTUvwxYZ0123456789")
        ),
        field(
            "chat_id",
            "Chat ID",
            "text",
            false,
            Some("-1001234567890 or @channelname")
        ),
    ])
}

pub fn stored_token(config: &Value) -> &str {
    config_text(config, "bot_token")
}

pub fn chat_id(config: &Value) -> &str {
    config_text(config, "chat_id")
}

/// The config to store. On an update, an empty bot token keeps the stored token.
pub fn config(input: &ConfigInput, stored: Option<&Value>) -> Map<String, Value> {
    let token = input.bot_token.as_deref().map(str::trim).unwrap_or_default();
    let token = if token.is_empty() {
        stored.map(stored_token).unwrap_or_default()
    } else {
        token
    };
    let chat = input.chat_id.as_deref().map(str::trim).unwrap_or_default();

    let mut config = Map::new();
    config.insert("bot_token".to_owned(), Value::String(token.to_owned()));
    config.insert("chat_id".to_owned(), Value::String(chat.to_owned()));

    config
}

pub fn editable(config: &Value) -> Value {
    let chat = chat_id(config);

    json!({
        "bot_token": { "value": null, "set": !stored_token(config).is_empty() },
        "chat_id": { "value": chat, "set": !chat.is_empty() },
    })
}

/// The chat ID. It is not a secret.
pub fn target(config: &Value) -> String {
    chat_id(config).to_owned()
}

/// Whether the text has the form of a bot token: the digits of the bot ID, a colon, and 35 or
/// more letters, digits, `_` or `-`.
pub fn is_token(text: &str) -> bool {
    let Some((id, secret)) = text.split_once(':') else {
        return false;
    };

    text.len() <= MAX_TOKEN_LENGTH
        && !id.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit())
        && secret.len() >= 35
        && secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Whether the text is a chat ID: an integer of at most 20 digits (a group ID is negative), or
/// `@` and the public name of a channel (5 to 32 letters, digits or `_`, with a letter first).
pub fn is_chat_id(text: &str) -> bool {
    if let Some(name) = text.strip_prefix('@') {
        let bytes = name.as_bytes();

        return (5..=32).contains(&bytes.len())
            && bytes[0].is_ascii_alphabetic()
            && bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    }

    let digits = text.strip_prefix('-').unwrap_or(text);

    (1..=20).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// The `sendMessage` URL of the bot. It holds the token: never log it or show it.
pub fn api_url(token: &str) -> String {
    format!("https://{API_HOST}/bot{token}/sendMessage")
}

/// The body of `sendMessage`.
pub fn payload(message: &AlertMessage, chat_id: &str) -> Value {
    json!({
        "chat_id": chat_id,
        "text": text(message),
        "parse_mode": "HTML",
        "link_preview_options": { "is_disabled": true },
    })
}

/// The HTML text: the bold headline and the summary, the facts, and the link to the issue.
pub fn text(message: &AlertMessage) -> String {
    let mut blocks = vec![format!(
        "<b>{}</b>\n{}",
        escape(&cut(&message.headline(), HEADLINE_LENGTH)),
        escape(&cut(&message.summary(), SUMMARY_LENGTH)),
    )];

    let facts: Vec<String> = message
        .facts()
        .into_iter()
        .map(|(label, value)| format!("{label}: <code>{}</code>", escape(&cut(&value, FACT_LENGTH))))
        .collect();

    if !facts.is_empty() {
        blocks.push(facts.join("\n"));
    }

    let issues: Vec<String> = message
        .held_issues()
        .iter()
        .map(|issue| {
            format!(
                "{}: {}\n{}",
                escape(&issue.level),
                escape(&cut(&issue.short_title(), 123)),
                escape(&cut(&issue.url, ISSUE_URL_LENGTH))
            )
        })
        .collect();

    if !issues.is_empty() {
        blocks.push(issues.join("\n"));
    }

    // A plain URL: Telegram makes it a link. An `<a href>` to a local APP_URL can fail the parse.
    if let Some(url) = message.url() {
        blocks.push(format!("{}: {}", message.url_label(), escape(&cut(url, URL_LENGTH))));
    }

    blocks.join("\n\n")
}

/// The three characters that the HTML parse mode reads as markup.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The text with at most `max` UTF-16 units. A longer text loses its end, the white space at the
/// new end, and gets `...`. The cut is between two characters.
pub fn cut(value: &str, max: usize) -> String {
    if value.encode_utf16().count() <= max {
        return value.to_owned();
    }

    let room = max.saturating_sub(3);
    let mut used = 0;
    let mut kept = String::new();

    for character in value.chars() {
        let next = used + character.len_utf16();

        if next > room {
            break;
        }

        used = next;
        kept.push(character);
    }

    format!("{}...", text::rtrim(&kept))
}

pub async fn send(channel: &NotificationChannel, message: &AlertMessage) -> Result<(), SendError> {
    let body = json::encode(&payload(message, chat_id(&channel.config)))
        .map_err(|_| SendError::Other("JsonException".to_owned()))?;
    let url = api_url(stored_token(&channel.config));

    url::post_checked(ChannelType::Telegram, channel, &url, body, |_| Vec::new())
        .await
        .map_err(|error| match error {
            url::PostError::Send(error) => error,
            url::PostError::Http(failed) => {
                let failure = Failure::from_post(&failed);
                tracing::warn!(channel = channel.id, failure = ?failure, "The Telegram send failed.");

                SendError::Telegram(failure)
            }
        })
}

/// Why the Bot API refused a message. The answer of Telegram gives the kind. The safe text of
/// each kind is fixed, so no text of the answer reaches a page or a stored error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// HTTP 429, with `parameters.retry_after` in seconds when the answer has it.
    RateLimited { retry_after: Option<u64> },
    /// HTTP 401 or 404: Telegram does not know the bot token.
    BadToken(u16),
    /// HTTP 400 "chat not found".
    ChatNotFound,
    /// HTTP 400: the group became a supergroup with a new chat ID.
    Migrated { chat_id: i64 },
    /// Any other HTTP 400.
    BadRequest,
    /// HTTP 403: the user blocked the bot.
    Blocked,
    /// HTTP 403: the bot is not a member of the group or the channel.
    NotMember,
    /// HTTP 403: the user never started a chat with the bot.
    CannotStart,
    /// Any other HTTP 403, for example a bot with no right to send messages.
    Forbidden,
    /// Any other status, for example a 5xx answer.
    Status(u16),
    /// No answer in time, or no connection.
    Connection,
}

impl Failure {
    /// The kind of a failed post. It reads only `description` and `parameters` of the answer.
    pub fn from_post(failed: &FailedPost) -> Self {
        let HttpFailure::Status(status) = failed.failure else {
            return Self::Connection;
        };
        let answer: Value = serde_json::from_str(&failed.answer).unwrap_or(Value::Null);
        let description = answer
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let parameter = |name: &str| answer.get("parameters").and_then(|parameters| parameters.get(name));

        match status {
            429 => Self::RateLimited {
                retry_after: parameter("retry_after")
                    .and_then(Value::as_u64)
                    .map(|seconds| seconds.clamp(1, MAX_RETRY_AFTER)),
            },
            401 | 404 => Self::BadToken(status),
            400 => match parameter("migrate_to_chat_id").and_then(Value::as_i64) {
                Some(chat_id) => Self::Migrated { chat_id },
                None if description.contains("chat not found") => Self::ChatNotFound,
                None => Self::BadRequest,
            },
            403 if description.contains("blocked") => Self::Blocked,
            403 if description.contains("kicked") || description.contains("not a member") => Self::NotMember,
            403 if description.contains("initiate") => Self::CannotStart,
            403 => Self::Forbidden,
            _ => Self::Status(status),
        }
    }

    /// Whether another try cannot succeed. A person must change the channel or the chat first.
    pub fn is_permanent(&self) -> bool {
        !matches!(self, Self::RateLimited { .. } | Self::Status(_) | Self::Connection)
    }

    /// The wait that Telegram asked for, in seconds.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            Self::RateLimited { retry_after } => *retry_after,
            _ => None,
        }
    }

    /// The safe text for the channel list and the toast of "Send a test".
    pub fn message(&self) -> String {
        match self {
            Self::RateLimited { retry_after: Some(1) } => {
                "Telegram returned HTTP 429. It limits the rate of messages. Try again in 1 second.".to_owned()
            }
            Self::RateLimited {
                retry_after: Some(seconds),
            } => {
                format!("Telegram returned HTTP 429. It limits the rate of messages. Try again in {seconds} seconds.")
            }
            Self::RateLimited { retry_after: None } => {
                "Telegram returned HTTP 429. It limits the rate of messages. Try again in a minute.".to_owned()
            }
            Self::BadToken(status) => {
                format!("Telegram refused the bot token (HTTP {status}). Copy the token from @BotFather again.")
            }
            Self::ChatNotFound => "Telegram cannot find the chat (HTTP 400). Check the chat ID. For a group or a \
                                   channel, add the bot to it first."
                .to_owned(),
            Self::Migrated { chat_id } => {
                format!("The group is now a supergroup with a new chat ID (HTTP 400). Change the chat ID to {chat_id}.")
            }
            Self::BadRequest => "Telegram refused the message (HTTP 400). Check the chat ID.".to_owned(),
            Self::Blocked => {
                "The user blocked the bot (HTTP 403). The user must unblock the bot in Telegram.".to_owned()
            }
            Self::NotMember => {
                "The bot is not a member of the chat (HTTP 403). Add the bot to the group or the channel.".to_owned()
            }
            Self::CannotStart => {
                "The bot cannot start a chat with the user (HTTP 403). The user must press Start in the chat with the bot."
                    .to_owned()
            }
            Self::Forbidden => {
                "Telegram refused the message (HTTP 403). Give the bot the right to send messages in the chat."
                    .to_owned()
            }
            Self::Status(status) if *status >= 500 => {
                format!("Telegram returned HTTP {status}. The destination has a problem. Try again later.")
            }
            Self::Status(status) => {
                format!("Telegram returned HTTP {status}. Check the bot token and the chat ID.")
            }
            Self::Connection => "Telegram did not answer in 10 seconds, or Mothtrap could not connect to it. Check \
                                 the network of this server, then try again."
                .to_owned(),
        }
    }
}
