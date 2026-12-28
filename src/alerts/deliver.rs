//! Sends a message to a channel and keeps the result on the channel: a failure writes
//! `last_error`, and a success clears it.
//!
//! A failure gives one safe text, for the channel list and for the toast of "Send a test". It
//! holds only a status code of the destination. The body of an HTTP answer and the text of a mail
//! server can hold a token or data of an internal service, so the text never shows them.

use laravel::db::{self, Values, col};

use crate::alerts::message::AlertMessage;
use crate::alerts::senders::{ChannelType, Delivery, SendError};
use crate::alerts::webhook_http::HttpFailure;
use crate::models::NotificationChannel;
use crate::support::utc;

/// The most characters of `last_error`.
const MAX_ERROR_CHARS: usize = 1000;

/// The start of the text of a close that Mothtrap tries again.
const CLOSE_WAITS: &str = "Mothtrap could not close an incident yet. It tries again each minute for 24 hours.";

/// The start of the text of a close that Mothtrap does not try again.
const CLOSE_LOST: &str = "Mothtrap could not close an incident. If the incident is open, close it in PagerDuty.";

/// A failed send, with the safe text.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ChannelSendFailed {
    pub message: String,
    /// Whether another try cannot succeed, for example a mail service that needs other settings.
    pub permanent: bool,
    /// The wait in seconds that the destination asked for before the next try.
    pub retry_after: Option<u64>,
}

/// Sends the message and keeps the result on the channel.
///
/// # Errors
///
/// Fails with [`ChannelSendFailed`] when the channel does not take the message. A database error
/// while the result is saved is a [`laravel::Error`].
pub async fn deliver(
    channel: &mut NotificationChannel,
    message: &AlertMessage,
) -> laravel::Result<Result<(), ChannelSendFailed>> {
    let result = match ChannelType::parse(&channel.channel_type) {
        Some(kind) => kind.send(channel, message).await,
        None => Err(SendError::Other("InvalidArgumentException".to_owned())),
    };

    save_result(channel, result).await
}

/// The result of the close of an incident.
#[derive(Debug, Clone, Copy)]
pub enum CloseResult<'a> {
    /// PagerDuty took the close.
    Sent,
    /// The close failed. Mothtrap tries it again.
    Waits(&'a SendError),
    /// Mothtrap does not try the close again.
    Lost(&'a SendError),
}

/// Keeps the result of a close on the channel. A lost close always shows. A close that waits never
/// replaces another failure, and a sent close clears only the text of a close that waited. So a later
/// close does not hide that an incident can stay open.
pub async fn save_close(channel: &mut NotificationChannel, result: CloseResult<'_>) -> laravel::Result<()> {
    let waits = channel
        .last_error
        .as_deref()
        .is_some_and(|error| error.starts_with(CLOSE_WAITS));

    let (context, error) = match result {
        CloseResult::Sent if waits => return save_error(channel, None).await,
        CloseResult::Waits(error) if waits || channel.last_error.is_none() => (CLOSE_WAITS, error),
        CloseResult::Lost(error) => (CLOSE_LOST, error),
        CloseResult::Sent | CloseResult::Waits(_) => return Ok(()),
    };
    let message = format!("{context} {}", safe_message(error, &channel.channel_type));

    save_error(channel, Some(message.chars().take(MAX_ERROR_CHARS).collect())).await
}

/// Writes the result of a send to the channel.
async fn save_result(
    channel: &mut NotificationChannel,
    result: Result<Delivery, SendError>,
) -> laravel::Result<Result<(), ChannelSendFailed>> {
    match result {
        // The channel sent nothing, so an old failure stays.
        Ok(Delivery::NotNeeded) => Ok(Ok(())),
        Ok(Delivery::Sent) => {
            if channel.last_error.is_some() {
                save_error(channel, None).await?;
            }

            Ok(Ok(()))
        }
        Err(error) => {
            let message = safe_message(&error, &channel.channel_type);
            let stored: String = message.chars().take(MAX_ERROR_CHARS).collect();
            let permanent = error.is_permanent();
            let retry_after = error.retry_after();

            save_error(channel, Some(stored)).await?;

            Ok(Err(ChannelSendFailed {
                message,
                permanent,
                retry_after,
            }))
        }
    }
}

/// Writes `last_error` and `last_error_at`, or clears both. The time binds through `support::utc`.
async fn save_error(channel: &mut NotificationChannel, error: Option<String>) -> laravel::Result<()> {
    let now = utc::now();
    let at = error.is_some().then_some(now);

    db::table("notification_channels")
        .filter(col("id").eq(channel.id))
        .update(
            Values::new()
                .set("last_error", error.clone())
                .set("last_error_at", at)
                .set("updated_at", now),
        )
        .await?;

    channel.last_error_at = error.is_some().then(|| laravel::now().timestamp());
    channel.last_error = error;

    Ok(())
}

/// The one safe text of a failure.
pub fn safe_message(error: &SendError, channel_type: &str) -> String {
    let channel_type = ChannelType::parse(channel_type).unwrap_or(ChannelType::Webhook);
    let destination = channel_type.destination();

    match error {
        SendError::Http(HttpFailure::Status(429)) => {
            format!("{destination} returned HTTP 429. It limits the rate of messages. Try again in a minute.")
        }
        SendError::Http(HttpFailure::Status(status)) if *status >= 500 => {
            format!("{destination} returned HTTP {status}. The destination has a problem. Try again later.")
        }
        SendError::Http(HttpFailure::Status(status)) => {
            format!(
                "{destination} returned HTTP {status}. {}",
                channel_type.refusal_fix(*status)
            )
        }
        SendError::Http(HttpFailure::Connection) => format!(
            "{destination} did not answer in 10 seconds, or Mothtrap could not connect to it. Check the URL, then try again."
        ),
        SendError::Refused(refused) => refused.to_string(),
        SendError::Telegram(failure) => failure.message(),
        SendError::PagerDuty(failure) => failure.message(),
        SendError::Mail(failure) => failure.to_string(),
        SendError::Other(kind) => format!("The send failed ({kind})."),
    }
}
