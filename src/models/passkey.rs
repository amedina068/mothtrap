use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::UserId;

/// The migration `2026_12_11_000800` drops this table. The model stays only so that every migrated
/// table has a model. Do not use it.
#[model]
pub struct Passkey {
    pub id: i64,
    pub user_id: UserId,
    pub name: String,
    pub credential_id: String,
    pub credential: serde_json::Value,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
