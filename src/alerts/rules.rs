//! The validation rules of the channel forms that need code: the URL check of `WebhookUrl`, the
//! format of a Telegram bot token and chat ID, the format of a PagerDuty integration key, and the
//! rules of each channel type.

use laravel::validation::{Field, Rule, RuleError, Rules, ValidationRule};

use crate::alerts::senders::url::{MAX_URL_LENGTH, stored_url};
use crate::alerts::senders::{ChannelType, pagerduty, telegram};
use crate::alerts::webhook_url;

/// The check of a webhook URL: the host of the service, and the SSRF guard.
pub struct WebhookUrlRule(pub ChannelType);

impl ValidationRule for WebhookUrlRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(url) = field.value.and_then(|value| value.as_str()) else {
            return Ok(());
        };

        match webhook_url::error(self.0, url).await? {
            Some(refused) => Err(field.reject(refused.into_message())),
            None => Ok(()),
        }
    }
}

/// The form of a Telegram bot token. The Bot API host is fixed, so the URL check does not apply.
pub struct TelegramTokenRule;

impl ValidationRule for TelegramTokenRule {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|value| value.as_str()).map(str::trim) {
            Some(token) if !token.is_empty() && !telegram::is_token(token) => Err(field.reject(
                "The bot token must have the form 123456789:ABC, with 35 or more letters, digits, _ or - after the colon. Copy it from @BotFather.",
            )),
            _ => Ok(()),
        }
    }
}

/// The form of a Telegram chat ID.
pub struct TelegramChatRule;

impl ValidationRule for TelegramChatRule {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|value| value.as_str()).map(str::trim) {
            Some(chat) if !telegram::is_chat_id(chat) => Err(field.reject(
                "The chat ID must be a number, for example -1001234567890 for a group, or @ and the name of a public channel.",
            )),
            _ => Ok(()),
        }
    }
}

/// The form of a PagerDuty integration key. The host of the Events API is fixed, so the URL check does
/// not apply.
pub struct RoutingKeyRule;

impl ValidationRule for RoutingKeyRule {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|value| value.as_str()).map(str::trim) {
            Some(key) if !key.is_empty() && !pagerduty::is_routing_key(key) => Err(field.reject(
                "The integration key must have 32 characters. Copy it from the Events API v2 integration of your PagerDuty service.",
            )),
            _ => Ok(()),
        }
    }
}

/// Adds the rules of the fields of a channel type. On an update, `stored` is the stored config.
pub fn for_type(rules: Rules, channel_type: ChannelType, stored: Option<&serde_json::Value>) -> Rules {
    match channel_type {
        ChannelType::Email => rules.field("address", [Rule::required(), Rule::email(), Rule::max_length(255)]),
        ChannelType::Telegram => {
            let mut token = Vec::new();

            if stored.is_none_or(|config| telegram::stored_token(config).is_empty()) {
                token.push(Rule::required());
            }

            token.extend([
                Rule::bail(),
                Rule::string(),
                Rule::max_length(telegram::MAX_TOKEN_LENGTH),
                Rule::custom(TelegramTokenRule),
            ]);

            rules.field("bot_token", token).field(
                "chat_id",
                [
                    Rule::required(),
                    Rule::bail(),
                    Rule::string(),
                    Rule::max_length(telegram::MAX_CHAT_ID_LENGTH),
                    Rule::custom(TelegramChatRule),
                ],
            )
        }
        ChannelType::PagerDuty => {
            let mut key = Vec::new();

            if stored.is_none_or(|config| pagerduty::stored_key(config).is_empty()) {
                key.push(Rule::required());
            }

            key.extend([Rule::bail(), Rule::string(), Rule::custom(RoutingKeyRule)]);

            rules
                .field("routing_key", key)
                .field("region", [Rule::string(), Rule::one_of(pagerduty::Region::NAMES)])
        }
        _ => {
            let mut url = Vec::new();

            if stored.is_none_or(|config| stored_url(config).is_empty()) {
                url.push(Rule::required());
            }

            url.extend([
                Rule::bail(),
                Rule::string(),
                Rule::max_length(MAX_URL_LENGTH),
                Rule::custom(WebhookUrlRule(channel_type)),
            ]);

            rules.field("url", url)
        }
    }
}
