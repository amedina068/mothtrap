use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::UserId;

/// The state of a device login.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeviceAuthorizationStatus {
    /// The user did not approve or deny yet.
    Pending,
    /// The user approved. The next poll creates the token.
    Approved,
    /// The user denied. The client gets no token.
    Denied,
    /// A poll created the token. The device code is spent.
    Used,
}

/// One device login of the client CLI (RFC 8628). The row keeps the SHA-256 of the device code and
/// never a token value. The token is made at the first poll after the approval.
#[model]
pub struct DeviceAuthorization {
    pub id: i64,
    /// The first 16 characters of the device code. The poll finds the row with it.
    #[serde(skip)]
    pub device_code_selector: String,
    /// The SHA-256 of the whole device code, as hex.
    #[serde(skip)]
    pub device_code_hash: String,
    /// The user code with no dash, for example `BCDFGHJK`.
    #[serde(skip)]
    pub user_code: String,
    pub client_name: String,
    /// The product abilities of the token, as a JSON list.
    pub abilities: String,
    #[default]
    pub status: DeviceAuthorizationStatus,
    /// The user that approved or denied.
    pub user_id: Option<UserId>,
    /// The token that a poll created.
    pub token_id: Option<i64>,
    /// The expiry of the token that the user chose. Null for a token with no expiry.
    pub token_expires_at: Option<Timestamp>,
    /// The end of the login. After it, the codes do not work.
    pub expires_at: Timestamp,
    pub last_polled_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl DeviceAuthorization {
    /// The abilities of the row. A list that does not parse is empty.
    pub fn ability_list(&self) -> Vec<String> {
        serde_json::from_str(&self.abilities).unwrap_or_default()
    }

    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.expires_at <= now
    }
}
