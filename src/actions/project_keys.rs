//! The writes of the client keys of a project: the rustybar keys, the Sentry DSN keys and the
//! Rollbar access tokens. The ingest reloads its key cache within 5 seconds of a change, because
//! each write changes `updated_at` or the row count.
//!
//! A new key has the format that the ingest expects. A Sentry key and a Rollbar token are 32
//! lowercase hex characters (`bin2hex(random_bytes(16))` in the PHP app). A rustybar key is a
//! prefix and 32 lowercase hex characters: `rbs_` for a server key and `rbp_` for a browser key
//! (PROTOCOL.md, section 3).

use laravel::model::{create, update};
use laravel::validation::Sometimes;

use crate::models::{KeyKind, KeyScope, KeyValue, ProjectId, ProjectKey};
use crate::services::random;

/// The prefix of a rustybar server key. The key is a secret for the back end.
pub const SERVER_KEY_PREFIX: &str = "rbs_";

/// The prefix of a rustybar browser key. The key is public and goes into the front end.
pub const BROWSER_KEY_PREFIX: &str = "rbp_";

/// The name of the server key that a new project gets.
pub const DEFAULT_SERVER_KEY: &str = "Server key";

/// The name of the browser key that a new project gets.
pub const DEFAULT_BROWSER_KEY: &str = "Browser key";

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

/// A new value of a Sentry key or a Rollbar token: 32 lowercase hex characters.
pub fn new_public_key() -> laravel::Result<String> {
    random::hex(16)
}

/// A new rustybar server key: `rbs_` and 32 lowercase hex characters.
pub fn new_server_key() -> laravel::Result<String> {
    Ok(format!("{SERVER_KEY_PREFIX}{}", random::hex(16)?))
}

/// A new rustybar browser key: `rbp_` and 32 lowercase hex characters.
pub fn new_browser_key() -> laravel::Result<String> {
    Ok(format!("{BROWSER_KEY_PREFIX}{}", random::hex(16)?))
}

/// A new value in the format of the kind and the scope. A rustybar key that is not a browser key
/// gets the format of a server key, because that format is the secret one.
fn new_value(kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<KeyValue> {
    let value = match (kind, scope) {
        (KeyKind::Rustybar, Some(KeyScope::Browser)) => new_browser_key()?,
        (KeyKind::Rustybar, _) => new_server_key()?,
        (KeyKind::Sentry | KeyKind::Rollbar, _) => new_public_key()?,
    };

    Ok(KeyValue::from(value))
}

pub async fn create_key(project_id: ProjectId, key: NewKey) -> laravel::Result<ProjectKey> {
    let scope = match key.kind {
        KeyKind::Rollbar | KeyKind::Rustybar => key.scope,
        KeyKind::Sentry => None,
    };

    create!(ProjectKey {
        project_id,
        name: key.name.trim(),
        kind: key.kind,
        public_key: new_value(key.kind, scope)?,
        scope,
        rate_limit_per_minute: key.rate_limit_per_minute,
    })
    .await
}

/// Gives a project one rustybar server key and one rustybar browser key, with no own rate limit.
pub async fn create_rustybar_keys(project_id: ProjectId) -> laravel::Result<()> {
    for (name, scope) in [
        (DEFAULT_SERVER_KEY, KeyScope::Server),
        (DEFAULT_BROWSER_KEY, KeyScope::Browser),
    ] {
        create_key(
            project_id,
            NewKey {
                name: name.to_owned(),
                kind: KeyKind::Rustybar,
                scope: Some(scope),
                rate_limit_per_minute: None,
            },
        )
        .await?;
    }

    Ok(())
}

/// Gives a project the legacy keys that a new project got before v0.4.0: a Sentry key, a Rollbar
/// server token and a Rollbar browser token. `install --legacy-keys` and
/// `project:create --legacy-keys` use it until v1.0.0 removes the Sentry and Rollbar routes.
pub async fn create_legacy_keys(project_id: ProjectId) -> laravel::Result<()> {
    for (name, kind, scope) in [
        ("Default", KeyKind::Sentry, None),
        ("Default server token", KeyKind::Rollbar, Some(KeyScope::PostServerItem)),
        (
            "Default browser token",
            KeyKind::Rollbar,
            Some(KeyScope::PostClientItem),
        ),
    ] {
        create_key(
            project_id,
            NewKey {
                name: name.to_owned(),
                kind,
                scope,
                rate_limit_per_minute: None,
            },
        )
        .await?;
    }

    Ok(())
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

/// Gives the key a new value in the same format. The old value stops working within 5 seconds,
/// so each SDK must get the new key, DSN or token.
pub async fn rotate_key(key: &mut ProjectKey) -> laravel::Result<()> {
    let public_key = new_value(key.kind, key.scope)?;

    update!(key { public_key }).await
}

#[cfg(test)]
mod tests {
    use super::{BROWSER_KEY_PREFIX, SERVER_KEY_PREFIX, new_browser_key, new_public_key, new_server_key};

    /// The form of PROTOCOL.md, section 3: `^rb[sp]_[0-9a-f]{32}$`.
    fn has_form(key: &str, prefix: &str) -> bool {
        key.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    }

    #[test]
    fn a_server_key_and_a_browser_key_have_the_protocol_form() {
        let server = new_server_key().unwrap();
        let browser = new_browser_key().unwrap();

        assert_eq!(SERVER_KEY_PREFIX, "rbs_");
        assert_eq!(BROWSER_KEY_PREFIX, "rbp_");
        assert!(has_form(&server, "rbs_"));
        assert!(has_form(&browser, "rbp_"));
        assert_eq!(server.len(), 36);
        assert_ne!(new_server_key().unwrap(), server);
        assert_ne!(new_browser_key().unwrap(), browser);
    }

    #[test]
    fn a_legacy_key_has_no_prefix() {
        let key = new_public_key().unwrap();

        assert!(has_form(&key, ""));
    }
}
