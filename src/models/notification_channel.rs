use laravel::model::model;
use laravel::time::Timestamp;

/// An email, Slack, Discord or webhook channel of an organization.
#[model]
pub struct NotificationChannel {
    pub id: i64,
    pub organization_id: i64,
    #[column("type")]
    pub channel_type: String,
    pub name: String,
    /// The address, the URL and the signing secret, encrypted with APP_KEY. The alerts slice
    /// decides the format. Never send it in a prop.
    #[serde(skip)]
    pub config: String,
    #[default]
    pub is_active: bool,
    pub last_error: Option<String>,
    pub last_error_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
