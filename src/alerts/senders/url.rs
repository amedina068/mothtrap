//! The shared parts of the types that post JSON to the URL of the channel: Slack, Teams, Google
//! Chat, Discord and the generic webhook. The URL holds a token, so it is a secret: the edit form never gets it back.
//! Telegram builds its URL from the bot token, and PagerDuty has a fixed URL. Both also post through
//! [`post_checked`].

use serde_json::{Map, Value, json};

use super::{ChannelType, ConfigInput, SendError, config_text, field};
use crate::alerts::json;
use crate::alerts::webhook_http::{FailedPost, WebhookHttp, WebhookRequest};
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

/// The scheme and the host of the stored URL, with `…` for all the rest.
pub fn target(config: &Value) -> String {
    let (scheme, authority, _) = split(stored_url(config));

    format!("{scheme}://{authority}/…")
}

/// The URL for a debug text of the server: the scheme, the host and the path, with `…` for the last
/// path segment. The token of a Slack or Discord URL is the last segment, so no part of it shows.
/// The query is never shown, because it holds the secret of a Teams or Google Chat URL.
///
/// The token of a Telegram Bot API URL is the first segment (`/bot<token>/sendMessage`), so the
/// mask of that host is `https://api.telegram.org/bot…`.
pub fn mask(url: &str) -> String {
    let (scheme, authority, path_and_more) = split(url);

    if authority.eq_ignore_ascii_case(super::telegram::API_HOST) {
        return format!("{scheme}://{authority}/bot…");
    }

    let path_end = path_and_more.find(['?', '#']).unwrap_or(path_and_more.len());
    let path = path_and_more[..path_end].trim_end_matches('/');
    let path = match path.rfind('/') {
        Some(slash) if !path.is_empty() => format!("{}/…", &path[..slash]),
        _ if path.is_empty() => String::new(),
        _ => "/…".to_owned(),
    };

    format!("{scheme}://{authority}{path}")
}

/// The scheme, the host with its port, and the text after them. The user and the password of the
/// URL are not in a part. A web client reads `\` as `/`.
fn split(url: &str) -> (&str, &str, &str) {
    let (scheme, rest) = match url.split_once(':') {
        Some((scheme, rest)) if rest.starts_with(['/', '\\']) => (scheme, rest.trim_start_matches(['/', '\\'])),
        _ => ("https", url),
    };
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, path_and_more) = rest.split_at(end);
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);

    (scheme, host, path_and_more)
}

/// Posts the payload to the stored URL. It sends through [`post_checked`].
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
    post_checked(channel_type, channel, stored_url(&channel.config), body, headers)
        .await
        .map_err(|error| match error {
            PostError::Send(error) => error,
            PostError::Http(failed) => SendError::Http(failed.failure),
        })
}

/// Why [`post_checked`] failed.
#[derive(Debug)]
pub enum PostError {
    /// The send stopped before the request, for example on a URL that the SSRF check refused.
    Send(SendError),
    /// The destination answered with an error, or did not answer.
    Http(FailedPost),
}

/// Posts the body to `url`. This is the only path to the network for a type that posts JSON. It
/// checks the URL again, because the DNS answer can change after the save, and pins the
/// connection to the checked addresses. The URL can hold a token, so no log line shows it.
pub async fn post_checked(
    channel_type: ChannelType,
    channel: &NotificationChannel,
    url: &str,
    body: String,
    headers: impl FnOnce(&str) -> Vec<(String, String)>,
) -> Result<(), PostError> {
    let checked = webhook_url::inspect(channel_type, url)
        .await
        .map_err(|error| {
            tracing::warn!(
                channel = channel.id,
                error = %format_args!("{error:#}"),
                "The URL check of a send failed."
            );

            PostError::Send(SendError::Other("DnsError".to_owned()))
        })?
        .map_err(|refused| PostError::Send(SendError::Refused(refused)))?;

    let http = laravel::resolve::<WebhookHttp>().await.map_err(|error| {
        tracing::warn!(
            channel = channel.id,
            error = %format_args!("{error:#}"),
            "The webhook client is not available."
        );

        PostError::Send(SendError::Other("ContainerError".to_owned()))
    })?;

    http.post_with_answer(WebhookRequest {
        url: checked.url,
        pin: checked.pin,
        headers: headers(&body),
        body,
    })
    .await
    .map_err(PostError::Http)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A web client reads `\` as `/`, so a stored URL can have it before the secret.
    #[test]
    fn no_target_shows_the_text_after_a_backslash() {
        for (url, host) in [
            ("https://hooks.example.com\\SECRET", "https://hooks.example.com/…"),
            ("https:\\\\hooks.example.com\\SECRET", "https://hooks.example.com/…"),
            (
                "https:\\\\hooks.example.com:8443/SECRET",
                "https://hooks.example.com:8443/…",
            ),
            (
                "https://user:SECRET@hooks.example.com\\@SECRET",
                "https://hooks.example.com/…",
            ),
        ] {
            assert_eq!(target(&json!({ "url": url })), host, "{url}");
            assert_eq!(mask(url), host, "{url}");
        }

        assert_eq!(
            mask("https://hooks.example.com/services\\SECRET"),
            "https://hooks.example.com/…"
        );
        assert_eq!(
            mask("https://hooks.example.com/services/SECRET"),
            "https://hooks.example.com/services/…"
        );
    }
}
