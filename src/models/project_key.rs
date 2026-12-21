use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use laravel::db::{Decode, Nullable, Row, Value};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::actions::project_keys;
use crate::models::ProjectId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// A Sentry key of v0.8.0 and older. No route accepts it.
    Sentry,
    /// A Rollbar token of v0.8.0 and older. No route accepts it.
    Rollbar,
    /// A key of the Mothtrap ingest protocol v1. Its scope is `server` or `browser`. The stored
    /// value is `rustybar`, the name of v0.4.0, because the stored keys have it.
    Rustybar,
}

/// The scope of a Mothtrap key, or of a Rollbar token of v0.8.0 and older. A Sentry key has no
/// scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum KeyScope {
    /// A Rollbar server token of v0.8.0 and older.
    PostServerItem,
    /// A Rollbar browser token of v0.8.0 and older.
    PostClientItem,
    /// A Mothtrap server key (`mts_`, or `rbs_` of v0.4.0). It is a secret for the back end.
    Server,
    /// A Mothtrap browser key (`mtp_`, or `rbp_` of v0.4.0). It is public and goes into the front end.
    Browser,
}

/// A Mothtrap key, or a Sentry key or Rollbar token of v0.8.0 and older. The ingest writes only
/// `last_used_at`, and reloads its key cache when `MAX(updated_at)` changes.
#[model]
pub struct ProjectKey {
    pub id: i64,
    pub project_id: ProjectId,
    pub name: String,
    pub kind: KeyKind,
    /// A server token is a secret. Never send it in a prop, except one time in a flash. For a
    /// Mothtrap server key, the column holds only a digest (`project_keys::digest`). The digest
    /// never goes out either.
    #[serde(skip)]
    pub public_key: KeyValue,
    pub scope: Option<KeyScope>,
    #[default]
    pub is_active: bool,
    pub rate_limit_per_minute: Option<i32>,
    /// The allowed origins of a browser key: a JSON list of origins. Null allows each origin.
    /// `project_keys::update_key` stores only a checked list (`support::allowed_origins`).
    pub allowed_origins: Option<serde_json::Value>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The value of a key (`project_keys.public_key`). A server token or key is a secret, so the
/// debug output is `KeyValue([redacted])`. The type has no `Display` and no `Serialize`: read the
/// text with `as_str` (or through `Deref`) where the value must go out.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyValue(String);

impl KeyValue {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for KeyValue {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl Deref for KeyValue {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for KeyValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("KeyValue([redacted])")
    }
}

impl Decode for KeyValue {
    fn decode(row: &Row, index: usize) -> laravel::Result<Self> {
        String::decode(row, index).map(Self)
    }
}

impl Nullable for KeyValue {
    fn null() -> Value<'static> {
        Value::Text(None)
    }
}

impl From<KeyValue> for Value<'_> {
    fn from(value: KeyValue) -> Self {
        Self::Text(Some(Cow::Owned(value.0)))
    }
}

impl<'a> From<&'a KeyValue> for Value<'a> {
    fn from(value: &'a KeyValue) -> Self {
        Self::Text(Some(Cow::Borrowed(&value.0)))
    }
}

impl<'a> From<&&'a KeyValue> for Value<'a> {
    fn from(value: &&'a KeyValue) -> Self {
        (*value).into()
    }
}

impl ProjectKey {
    /// A Mothtrap server key. It can write any event to the project, so a page shows it masked. A
    /// Mothtrap browser key is public by design.
    pub fn is_server_token(&self) -> bool {
        self.kind == KeyKind::Rustybar && self.scope == Some(KeyScope::Server)
    }

    /// True for a Mothtrap browser key. Only this key can have a list of allowed origins.
    pub fn is_browser_key(&self) -> bool {
        self.kind == KeyKind::Rustybar && self.scope == Some(KeyScope::Browser)
    }

    /// The stored allowed origins, or `None` when the key allows each origin.
    pub fn allowed_origins_list(&self) -> Option<Vec<String>> {
        self.allowed_origins
            .as_ref()
            .and_then(|value| serde_json::from_value::<Vec<String>>(value.clone()).ok())
            .filter(|list| !list.is_empty())
    }

    /// The value that a page may show: the full key, or the masked form of a server key. A
    /// Mothtrap server key shows its prefix (`mts_`, or `rbs_` for a key of v0.4.0), 28 dots and
    /// the last 4 characters of the key, which its digest keeps.
    pub fn visible_public_key(&self) -> String {
        if !self.is_server_token() {
            return self.public_key.to_string();
        }

        let hint = project_keys::digest_hint(&self.public_key).unwrap_or("••••");
        let prefix = project_keys::server_prefix(&self.public_key).unwrap_or(project_keys::SERVER_KEY_PREFIX);

        format!("{prefix}{}{hint}", "•".repeat(28))
    }
}
