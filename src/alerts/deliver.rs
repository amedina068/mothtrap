//! Sends a message to a channel and keeps the result on the channel: a failure writes
//! `last_error`, and a success clears it.
//!
//! A failure gives one safe text, for the channel list and for the toast of "Send a test". It
//! holds only a status code of the destination. The body of an HTTP answer and the text of a mail
//! server can hold a token or data of an internal service, so the text never shows them.

use laravel::model::update;

use crate::alerts::message::AlertMessage;
use crate::alerts::senders::{ChannelType, SendError};
use crate::alerts::webhook_http::HttpFailure;
use crate::models::NotificationChannel;

/// The most characters of `last_error`.
const MAX_ERROR_CHARS: usize = 1000;

/// A failed send, with the safe text.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ChannelSendFailed {
    pub message: String,
    /// Whether another try cannot succeed, for example a permanent refusal of the mail server.
    pub permanent: bool,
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

    match result {
        Ok(()) => {
            if channel.last_error.is_some() {
                update!(channel {
                    last_error: None::<String>,
                    last_error_at: None::<laravel::time::Timestamp>,
                })
                .await?;
            }

            Ok(Ok(()))
        }
        Err(error) => {
            let message = safe_message(&error, &channel.channel_type);
            let stored: String = message.chars().take(MAX_ERROR_CHARS).collect();
            let permanent = matches!(&error, SendError::Mail(failure) if failure.permanent);

            update!(channel {
                last_error: Some(stored),
                last_error_at: Some(laravel::now().timestamp()),
            })
            .await?;

            Ok(Err(ChannelSendFailed { message, permanent }))
        }
    }
}

/// The one safe text of a failure.
pub fn safe_message(error: &SendError, channel_type: &str) -> String {
    let destination = ChannelType::parse(channel_type).map_or("The webhook", ChannelType::destination);

    match error {
        SendError::Http(HttpFailure::Status(429)) => {
            format!("{destination} returned HTTP 429. It limits the rate of messages. Try again in a minute.")
        }
        SendError::Http(HttpFailure::Status(status)) if *status >= 500 => {
            format!("{destination} returned HTTP {status}. The destination has a problem. Try again later.")
        }
        SendError::Http(HttpFailure::Status(status)) => {
            format!("{destination} returned HTTP {status}. Check the webhook URL.")
        }
        SendError::Http(HttpFailure::Connection) => format!(
            "{destination} did not answer in 10 seconds, or rustybar could not connect to it. Check the URL, then try again."
        ),
        SendError::Refused(message) => message.clone(),
        SendError::Mail(failure) => {
            let code = failure.code.map(|code| format!(" (code {code})")).unwrap_or_default();

            format!("The mail server refused the email{code}. Check the MAIL_* settings of this instance.")
        }
        SendError::Other(kind) => format!("The send failed ({kind})."),
    }
}
