use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use laravel::db::{Decode, Nullable, Row, Value};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::ProjectId;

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
    pub project_id: ProjectId,
    pub name: String,
    pub kind: KeyKind,
    /// A Rollbar server token is a secret. Never send it in a prop, except one time in a flash.
    #[serde(skip)]
    pub public_key: KeyValue,
    pub scope: Option<KeyScope>,
    #[default]
    pub is_active: bool,
    pub rate_limit_per_minute: Option<i32>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The value of a key (`project_keys.public_key`). A Rollbar server token is a secret, so the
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
    /// The characters at the start of a masked server token that stay visible.
    const VISIBLE_CHARACTERS: usize = 4;

    /// A Rollbar `post_server_item` token. It can write any event to the project, so a page shows
    /// it masked. The DSN key and a `post_client_item`
    /// token are public by design.
    pub fn is_server_token(&self) -> bool {
        self.kind == KeyKind::Rollbar && self.scope == Some(KeyScope::PostServerItem)
    }

    /// The value that a page may show: the full key, or the first 4 characters of a server token
    /// and a dot for each other character.
    pub fn visible_public_key(&self) -> String {
        if !self.is_server_token() {
            return self.public_key.to_string();
        }

        self.public_key
            .chars()
            .enumerate()
            .map(|(index, character)| {
                if index < Self::VISIBLE_CHARACTERS {
                    character
                } else {
                    '•'
                }
            })
            .collect()
    }
}
