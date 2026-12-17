//! The writes of the client keys of a project: the Sentry DSN keys and the Rollbar access tokens.
//! The ingest reloads its key cache within 5 seconds of a change, because each write changes
//! `updated_at` or the row count.
//!
//! A new key has the format that the ingest expects: 32 lowercase hex characters
//! (`bin2hex(random_bytes(16))` in the PHP app).

use laravel::model::{create, update};
use laravel::validation::Sometimes;

use crate::models::{KeyKind, KeyScope, KeyValue, ProjectId, ProjectKey};
use crate::services::random;

/// The input of a new key. A Sentry key has no scope.
#[derive(Debug, Clone)]
pub struct NewKey {
    pub name: String,
    pub kind: KeyKind,
    pub scope: Option<KeyScope>,
    pub rate_limit_per_minute: Option<i32>,
}

/// The fields that an edit can change. A missing field keeps its value.
#[derive(Debug, Clone, Default)]
pub struct KeyChanges {
    pub name: Sometimes<String>,
    pub is_active: Sometimes<bool>,
    pub rate_limit_per_minute: Sometimes<Option<i32>>,
}

/// A new key value: 32 lowercase hex characters.
pub fn new_public_key() -> laravel::Result<String> {
    random::hex(16)
}

pub async fn create_key(project_id: ProjectId, key: NewKey) -> laravel::Result<ProjectKey> {
    let scope = match key.kind {
        KeyKind::Rollbar => key.scope,
        KeyKind::Sentry => None,
    };

    create!(ProjectKey {
        project_id,
        name: key.name.trim(),
        kind: key.kind,
        public_key: KeyValue::from(new_public_key()?),
        scope,
        rate_limit_per_minute: key.rate_limit_per_minute,
    })
    .await
}

/// Changes the name or the rate limit, or turns the key on or off (revoke).
pub async fn update_key(key: &mut ProjectKey, changes: KeyChanges) -> laravel::Result<()> {
    let mut builder = key.update();

    if let Sometimes::Present(name) = changes.name {
        builder = builder.name(name.trim().to_owned());
    }

    if let Sometimes::Present(is_active) = changes.is_active {
        builder = builder.is_active(is_active);
    }

    if let Sometimes::Present(limit) = changes.rate_limit_per_minute {
        builder = builder.rate_limit_per_minute(limit);
    }

    builder.await
}

/// Gives the key a new value. The old value stops working within 5 seconds, so each SDK must get
/// the new DSN or token.
pub async fn rotate_key(key: &mut ProjectKey) -> laravel::Result<()> {
    let public_key = KeyValue::from(new_public_key()?);

    update!(key { public_key }).await
}
