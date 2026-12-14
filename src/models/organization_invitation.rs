use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::Role;

#[model]
pub struct OrganizationInvitation {
    pub id: i64,
    pub organization_id: i64,
    pub email: String,
    #[default]
    pub role: Role,
    /// The SHA-256 of the token in the invitation link.
    #[serde(skip)]
    pub token_hash: String,
    pub invited_by_user_id: Option<i64>,
    pub expires_at: Timestamp,
    pub accepted_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
