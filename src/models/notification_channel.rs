use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::OrganizationId;

/// An email, chat, PagerDuty or webhook channel of an organization. `alerts::senders::ChannelType` has
/// the types.
///
/// `config` holds the address, the webhook URL, the signing secret, the Telegram bot token and the
/// PagerDuty integration key, so it is encrypted at rest with `APP_KEY`. The format is the format of the Laravel
/// `encrypted:array` cast, so the PHP app and this app read the same rows:
///
/// - The plain text is the JSON object of the config, for example
///   `{"url":"https://hooks.example.com/x","secret":"whsec_..."}`.
/// - The cipher is AES-256-CBC (`APP_CIPHER`) with a random IV, and an HMAC-SHA256 of the IV and
///   the value with `APP_KEY`.
/// - The column holds the base64 of the JSON envelope `{"iv","value","mac","tag"}`.
/// - A read tries `APP_KEY`, then each key in `APP_PREVIOUS_KEYS`.
///
/// The framework `Encrypted<T>` writes and reads this format. `tests/alerts/channels.rs` reads a
/// value that the PHP app wrote. Never send `config` in a prop: send the masked target instead.
#[model]
pub struct NotificationChannel {
    pub id: i64,
    pub organization_id: OrganizationId,
    #[column("type")]
    pub channel_type: String,
    pub name: String,
    #[serde(skip)]
    pub config: Encrypted<serde_json::Value>,
    #[default]
    pub is_active: bool,
    pub last_error: Option<String>,
    pub last_error_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
