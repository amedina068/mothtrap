use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Sentry,
    Rollbar,
}

/// The scope of a Rollbar access token. A Sentry key has no scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum KeyScope {
    PostServerItem,
    PostClientItem,
}

/// A Sentry public key or a Rollbar access token. The ingest writes only `last_used_at`, and
/// reloads its key cache when `MAX(updated_at)` changes.
#[model]
pub struct ProjectKey {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub kind: KeyKind,
    /// A Rollbar server token is a secret. Never send it in a prop, except one time in a flash.
    #[serde(skip)]
    pub public_key: String,
    pub scope: Option<KeyScope>,
    #[default]
    pub is_active: bool,
    pub rate_limit_per_minute: Option<i32>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
