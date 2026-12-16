//! The validation rules of the channel forms that need code: the URL check of `WebhookUrl`, and
//! the rules of each channel type.

use laravel::validation::{Field, Rule, RuleError, Rules, ValidationRule};

use crate::alerts::senders::ChannelType;
use crate::alerts::senders::url::{MAX_URL_LENGTH, stored_url};
use crate::alerts::webhook_url;

/// The SSRF check of a Slack, Discord or webhook URL.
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

/// Adds the rules of the fields of a channel type. On an update, `stored` is the stored config.
pub fn for_type(rules: Rules, channel_type: ChannelType, stored: Option<&serde_json::Value>) -> Rules {
    match channel_type {
        ChannelType::Email => rules.field("address", [Rule::required(), Rule::email(), Rule::max_length(255)]),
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
