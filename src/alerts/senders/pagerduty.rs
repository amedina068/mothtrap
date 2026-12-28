//! PagerDuty: an alert opens an incident with the Events API v2. Mothtrap closes the incident when a
//! person resolves, mutes or deletes the issue (see `actions::alert_incidents`).
//!
//! The config holds `routing_key` (the integration key of a PagerDuty service) and `region`. The key is
//! a secret, the same as a Slack URL: the edit form never gets it back, and no prop, log line or error
//! text shows it. The key goes in the body, so the URL has no secret.
//!
//! The event text comes from the monitored app. Each value is one line with no control character, and
//! each value is cut, so an event is far below the limit of 512 KB. The only links are links to
//! Mothtrap.
//!
//! The formats and the limits are in
//! <https://docs.pagerduty.com/developer/send-alert-event> and
//! <https://docs.pagerduty.com/developer/events-api-v2-overview>.

use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Map, Value, json};
use sha2::Sha256;

use super::{ChannelType, ConfigInput, Delivery, SendError, config_text, field, url};
use crate::actions::alert_incidents;
use crate::alerts::json;
use crate::alerts::message::{AlertMessage, KIND_HELD};
use crate::alerts::text::card_line;
use crate::alerts::webhook_http::{FailedPost, HttpFailure};
use crate::models::NotificationChannel;
use crate::services::app_url;

/// The length of an integration key.
pub const KEY_LENGTH: usize = 32;

/// The most characters of `payload.summary`. The cuts count UTF-16 units, which are never fewer than
/// the characters.
pub const MAX_SUMMARY_LENGTH: usize = 1024;

/// The most units of the headline in the summary. A long project name does not hide the title.
const HEADLINE_LENGTH: usize = 400;

/// The most units of `source` and `group`. PagerDuty gives no limit for them.
const NAME_LENGTH: usize = 255;

/// The most units of a value in `custom_details`, and of the text of a link.
const DETAIL_LENGTH: usize = 1000;

/// The longest URL of a link. An event with a longer URL goes out with no link.
const URL_LENGTH: usize = 2000;

/// The wait after an HTTP 429, in seconds. The limit counts the events of the last 60 seconds.
const RATE_LIMIT_WAIT: u64 = 60;

/// The service region of a PagerDuty account.
///
/// PagerDuty sends the events of an EU key from the US host to the EU region, so `us` works for each
/// account. An EU team can choose `eu`, and its events then do not go through the US region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Us,
    Eu,
}

impl Region {
    /// The names in the config, the default first.
    pub const NAMES: [&str; 2] = ["us", "eu"];

    /// The region of a config. A config with no region uses `us`.
    fn of(config: &Value) -> Self {
        match config_text(config, "region") {
            "eu" => Self::Eu,
            _ => Self::Us,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Us => "us",
            Self::Eu => "eu",
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Self::Us => "events.pagerduty.com",
            Self::Eu => "events.eu.pagerduty.com",
        }
    }
}

pub fn fields() -> Value {
    let mut region = field("region", "Service region", "select", false, None);
    region["options"] = json!([
        { "value": Region::Us.name(), "label": "US" },
        { "value": Region::Eu.name(), "label": "EU (your PagerDuty address has .eu.)" },
    ]);

    json!([field("routing_key", "Integration key", "text", true, None), region])
}

pub fn stored_key(config: &Value) -> &str {
    config_text(config, "routing_key")
}

/// The config to store. On an update, an empty key keeps the stored key, and no region keeps the stored
/// region.
pub fn config(input: &ConfigInput, stored: Option<&Value>) -> Map<String, Value> {
    let key = input.routing_key.as_deref().map(str::trim).unwrap_or_default();
    let key = if key.is_empty() {
        stored.map(stored_key).unwrap_or_default()
    } else {
        key
    };
    let region = match input.region.as_deref() {
        Some("eu") => Region::Eu,
        Some("us") => Region::Us,
        _ => stored.map_or(Region::Us, Region::of),
    };

    let mut config = Map::new();
    config.insert("routing_key".to_owned(), Value::String(key.to_owned()));
    config.insert("region".to_owned(), Value::String(region.name().to_owned()));

    config
}

pub fn editable(config: &Value) -> Value {
    json!({
        "routing_key": { "value": null, "set": !stored_key(config).is_empty() },
        "region": { "value": Region::of(config).name(), "set": true },
    })
}

/// The host of the region. No part of the key shows.
pub fn target(config: &Value) -> String {
    Region::of(config).host().to_owned()
}

/// Whether the text has the form of an integration key. PagerDuty documents only the length, so the
/// check also takes the signs that a key of its REST API can have.
pub fn is_routing_key(text: &str) -> bool {
    text.len() == KEY_LENGTH
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+'))
}

/// The severity of a level of Mothtrap. PagerDuty has only these four.
pub fn severity(level: &str) -> &'static str {
    match level {
        "fatal" | "critical" => "critical",
        "warning" => "warning",
        "info" | "debug" => "info",
        _ => "error",
    }
}

/// The body of the event that opens an incident, or that adds an alert to the open incident with the
/// same `dedup_key`.
pub fn trigger(message: &AlertMessage, routing_key: &str, dedup_key: &str) -> Value {
    let project = message
        .project
        .as_ref()
        .map(|project| card_line(&project.name, NAME_LENGTH))
        .filter(|name| !name.is_empty());
    let environment = message.event.as_ref().and_then(|event| event.environment.as_deref());
    let source = match (&project, environment) {
        (Some(project), Some(environment)) if !environment.is_empty() => {
            card_line(&format!("{project} ({environment})"), NAME_LENGTH)
        }
        (Some(project), _) => project.clone(),
        (None, _) => "Mothtrap".to_owned(),
    };

    let mut payload = json!({
        "summary": summary(message),
        "source": source,
        "severity": severity_of(message),
        "timestamp": message.created_at,
        "class": message.kind,
        "custom_details": details(message),
    });
    if let Some(project) = project {
        payload["group"] = json!(project);
    }

    let mut event = json!({
        "routing_key": routing_key,
        "event_action": "trigger",
        "dedup_key": dedup_key,
        "payload": payload,
        "links": links(message),
        "client": "Mothtrap",
    });
    // PagerDuty shows `client_url` as the link to the client, so it opens the issue.
    let client_url = message.url().map_or_else(|| app_url::to("/channels"), str::to_owned);
    if client_url.len() <= URL_LENGTH {
        event["client_url"] = json!(client_url);
    }

    event
}

/// The body of the event that closes an incident.
pub fn close(routing_key: &str, dedup_key: &str) -> Value {
    json!({
        "routing_key": routing_key,
        "event_action": "resolve",
        "dedup_key": dedup_key,
    })
}

/// The title of the incident.
fn summary(message: &AlertMessage) -> String {
    let headline = card_line(&message.headline(), HEADLINE_LENGTH);

    if message.is_test() {
        return format!("{headline}. Mothtrap closes this incident now.");
    }
    if message.kind == KIND_HELD {
        return format!("{headline}. Mothtrap cannot close this incident. Close it in PagerDuty.");
    }

    card_line(&format!("{headline}: {}", message.summary()), MAX_SUMMARY_LENGTH)
}

/// The severity of the issue. The held alerts have the severity of their worst issue.
fn severity_of(message: &AlertMessage) -> &'static str {
    if message.is_test() {
        return "info";
    }

    match message.held_issues().first() {
        Some(issue) => severity(&issue.level),
        None => severity(message.level().unwrap_or("error")),
    }
}

fn details(message: &AlertMessage) -> Value {
    let mut details = Map::new();

    if message.issue.is_none() {
        details.insert(
            "Message".to_owned(),
            json!(card_line(&message.summary(), DETAIL_LENGTH)),
        );
    }
    for (label, value) in message.facts() {
        details.insert(label.to_owned(), json!(card_line(&value, DETAIL_LENGTH)));
    }

    Value::Object(details)
}

fn links(message: &AlertMessage) -> Vec<Value> {
    let page = message
        .url()
        .map(|url| (url.to_owned(), message.url_label().to_owned()));
    let held = message
        .held_issues()
        .into_iter()
        .map(|issue| (issue.url.clone(), format!("{}: {}", issue.level, issue.short_title())));

    page.into_iter()
        .chain(held)
        .filter(|(url, _)| url.len() <= URL_LENGTH)
        .map(|(url, text)| json!({ "href": url, "text": card_line(&text, DETAIL_LENGTH) }))
        .collect()
}

/// The `dedup_key` of the held alerts of a rule. The alerts have no issue, so a person closes the
/// incident, and the next held alerts of the rule go to the open one. Two servers can have a rule with
/// the same id, so the key is a hash with the `APP_KEY` of the server.
fn held_key(rule_id: i64) -> String {
    format!(
        "mothtrap-rule-{}",
        server_hash(&format!("pagerduty:{}:{rule_id}", app_url::root()))
    )
}

/// A name for the integration key of the channel, for the cache. PagerDuty limits the events of a key,
/// and many channels can have the same key. The name is a hash, so it does not show the key.
pub fn key_name(config: &Value) -> String {
    server_hash(&format!("pagerduty-key:{}", stored_key(config)))
}

/// The hash of the text with the `APP_KEY` of the server.
fn server_hash(text: &str) -> String {
    let secret = laravel::config().app.key.clone().unwrap_or_default();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes a key of any length");
    mac.update(text.as_bytes());

    hex::encode(mac.finalize().into_bytes())
}

/// Opens an incident for the alert, or adds the alert to the open incident of its issue.
pub async fn send(channel: &NotificationChannel, message: &AlertMessage) -> Result<Delivery, SendError> {
    if message.is_test() {
        return send_test(channel, message).await;
    }

    let Some(issue) = &message.issue else {
        // A held message of an old version has no rule id, so it opens its own incident.
        let dedup_key = message
            .held_rule_id()
            .map_or_else(|| format!("mothtrap-{}", message.delivery_id), held_key);

        return post(channel, &trigger(message, stored_key(&channel.config), &dedup_key))
            .await
            .map(|()| Delivery::Sent);
    };

    let opened = alert_incidents::open(channel.id, issue.id).await;
    let Some(dedup_key) = opened.map_err(|error| internal(channel, &error))? else {
        return Ok(Delivery::NotNeeded);
    };

    let sent = post(channel, &trigger(message, stored_key(&channel.config), &dedup_key)).await;

    // A person can take care of the issue while the event is on its way. The close of that change can
    // reach PagerDuty first and then does nothing, so close again. A send with no answer can have
    // opened the incident too, so this step does not read `sent`.
    //
    // If this step fails, the job tries the alert again. While the issue is open, that try does this step
    // again. One small gap is left: if a person closed the issue during the send, that try stops at `open`.
    // If the close of the person also reached PagerDuty before the event, the incident stays open there.
    close_unless_open(channel, &dedup_key).await?;

    sent.map(|()| Delivery::Sent)
}

/// Opens an incident and closes it at once, so no test incident stays open.
async fn send_test(channel: &NotificationChannel, message: &AlertMessage) -> Result<Delivery, SendError> {
    let dedup_key = format!("mothtrap-test-{}", message.delivery_id);

    if let Err(error) = post(channel, &trigger(message, stored_key(&channel.config), &dedup_key)).await {
        // PagerDuty can have the event when only its answer is lost.
        if error == SendError::PagerDuty(Failure::Connection) {
            close_unless_open(channel, &dedup_key).await?;
        }

        return Err(error);
    }

    if let Err(error) = resolve(channel, &dedup_key).await {
        tracing::warn!(channel = channel.id, failure = ?error, "The close of a test incident failed.");
        close_unless_open(channel, &dedup_key).await?;

        return Err(SendError::PagerDuty(Failure::TestIsOpen));
    }

    Ok(Delivery::Sent)
}

/// Closes the incident. PagerDuty ignores the event when the incident is not open.
pub async fn resolve(channel: &NotificationChannel, dedup_key: &str) -> Result<(), SendError> {
    post(channel, &close(stored_key(&channel.config), dedup_key)).await
}

async fn close_unless_open(channel: &NotificationChannel, dedup_key: &str) -> Result<(), SendError> {
    alert_incidents::close_unless_open(channel.id, dedup_key)
        .await
        .map_err(|error| internal(channel, &error))
}

/// An error of the database of Mothtrap. The log has the cause.
fn internal(channel: &NotificationChannel, error: &laravel::Error) -> SendError {
    tracing::warn!(
        channel = channel.id,
        error = %format_args!("{error:#}"),
        "Mothtrap could not read or save an incident."
    );

    SendError::Other("DatabaseError".to_owned())
}

async fn post(channel: &NotificationChannel, event: &Value) -> Result<(), SendError> {
    let body = json::encode(event).map_err(|_| SendError::Other("JsonException".to_owned()))?;
    let url = format!("https://{}/v2/enqueue", Region::of(&channel.config).host());

    url::post_checked(ChannelType::PagerDuty, channel, &url, body, |_| Vec::new())
        .await
        .map_err(|error| match error {
            url::PostError::Send(error) => error,
            url::PostError::Http(failed) => {
                let failure = Failure::from_post(&failed);
                tracing::warn!(channel = channel.id, failure = ?failure, "The PagerDuty send failed.");

                SendError::PagerDuty(failure)
            }
        })
}

/// Why the Events API refused an event. The status gives the kind, and the safe text of each kind is
/// fixed. The sender never reads the text of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// HTTP 400: a wrong integration key or a wrong event.
    BadRequest,
    /// HTTP 429.
    RateLimited,
    /// Any other status, for example a 5xx answer.
    Status(u16),
    /// No answer in time, or no connection.
    Connection,
    /// PagerDuty took the test and refused its close. Mothtrap tries the close again.
    TestIsOpen,
}

impl Failure {
    pub fn from_post(failed: &FailedPost) -> Self {
        match failed.failure {
            HttpFailure::Connection => Self::Connection,
            HttpFailure::Status(400) => Self::BadRequest,
            HttpFailure::Status(429) => Self::RateLimited,
            HttpFailure::Status(status) => Self::Status(status),
        }
    }

    /// Whether another try cannot succeed. Another try of a test opens a second incident.
    pub fn is_permanent(self) -> bool {
        matches!(self, Self::BadRequest | Self::TestIsOpen)
    }

    /// The wait before the next try, in seconds.
    pub fn retry_after(self) -> Option<u64> {
        (self == Self::RateLimited).then_some(RATE_LIMIT_WAIT)
    }

    /// The safe text for the channel list and the toast of "Send a test".
    pub fn message(self) -> String {
        match self {
            Self::BadRequest => "PagerDuty refused the event (HTTP 400). Copy the integration key from the Events API \
                                 v2 integration of your service again, and check the service region."
                .to_owned(),
            Self::RateLimited => {
                "PagerDuty returned HTTP 429. It limits the rate of events. Try again in a minute.".to_owned()
            }
            Self::Status(status) if status >= 500 => {
                format!("PagerDuty returned HTTP {status}. The destination has a problem. Try again later.")
            }
            Self::Status(status) => {
                format!("PagerDuty returned HTTP {status}. Check the integration key and the service region.")
            }
            Self::Connection => "PagerDuty did not answer in time, or Mothtrap could not connect to it. Check \
                                 the network of this server, then try again."
                .to_owned(),
            Self::TestIsOpen => "PagerDuty opened the test incident, but Mothtrap could not close it. Mothtrap tries \
                                 again. If the incident stays open, close it in PagerDuty."
                .to_owned(),
        }
    }
}
