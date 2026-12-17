use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{OrganizationId, Role, UserId};

#[model]
pub struct OrganizationInvitation {
    pub id: i64,
    pub organization_id: OrganizationId,
    pub email: String,
    #[default]
    pub role: Role,
    /// The SHA-256 of the token in the invitation link.
    #[serde(skip)]
    pub token_hash: String,
    pub invited_by_user_id: Option<UserId>,
    pub expires_at: Timestamp,
    pub accepted_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The link holds a random token, and the table keeps only its SHA-256, so a copy of the database
/// does not give a working link.
impl OrganizationInvitation {
    pub const LIFETIME_DAYS: i64 = 7;

    pub const TOKEN_LENGTH: usize = 48;

    /// A new token for an invitation link: 48 random letters and digits.
    pub fn new_token() -> String {
        laravel::str::random(Self::TOKEN_LENGTH)
    }

    /// The SHA-256 of a token, as 64 lowercase hex characters.
    pub fn hash_token(token: &str) -> String {
        hex::encode(Sha256::digest(token.as_bytes()))
    }

    pub async fn find_by_token(token: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::token_hash.eq(Self::hash_token(token)))
            .first()
            .await
    }

    /// Not accepted and not expired.
    pub fn is_pending(&self) -> bool {
        self.accepted_at.is_none() && self.expires_at.is_future()
    }
}
