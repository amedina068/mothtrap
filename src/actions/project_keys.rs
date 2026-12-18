//! The writes of the client keys of a project: the Mothtrap keys, the Sentry DSN keys and the
//! Rollbar access tokens. The ingest reloads its key cache within 5 seconds of a change, because
//! each write changes `updated_at` or the row count.
//!
//! A new key has the format that the ingest expects. A Sentry key and a Rollbar token are 32
//! lowercase hex characters (`bin2hex(random_bytes(16))` in the PHP app). A Mothtrap key is a
//! prefix and 32 lowercase hex characters: `mts_` for a server key and `mtp_` for a browser key
//! (PROTOCOL.md, section 3). The keys of protocol 1.0 have the prefixes `rbs_` and `rbp_`. They
//! keep working until v1.0.0, and each one keeps its prefix. A new key and a rotated key get the
//! new prefix. The stored `kind` of these keys stays `rustybar`.
//!
//! The database stores only a digest of a Mothtrap server key (see `digest`). The full key shows
//! one time: in the answer of the create or the rotate. A browser key, a Sentry key and a Rollbar
//! token stay in clear text.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::model::{create, update};
use laravel::validation::Sometimes;
use sha2::{Digest as _, Sha256};

use crate::models::{KeyKind, KeyScope, KeyValue, ProjectId, ProjectKey};
use crate::services::random;
use crate::support::allowed_origins;

/// The prefix of a new server key. The key is a secret for the back end.
pub const SERVER_KEY_PREFIX: &str = "mts_";

/// The prefix of a new browser key. The key is public and goes into the front end.
pub const BROWSER_KEY_PREFIX: &str = "mtp_";

/// The prefix of a server key of protocol 1.0. It keeps working until v1.0.0.
pub const OLD_SERVER_KEY_PREFIX: &str = "rbs_";

/// The prefix of a browser key of protocol 1.0. It keeps working until v1.0.0.
pub const OLD_BROWSER_KEY_PREFIX: &str = "rbp_";

/// The prefixes of a server key: the new one first.
pub const SERVER_KEY_PREFIXES: [&str; 2] = [SERVER_KEY_PREFIX, OLD_SERVER_KEY_PREFIX];

/// The prefixes of a browser key: the new one first.
pub const BROWSER_KEY_PREFIXES: [&str; 2] = [BROWSER_KEY_PREFIX, OLD_BROWSER_KEY_PREFIX];

/// The name of the server key that a new project gets.
pub const DEFAULT_SERVER_KEY: &str = "Server key";

/// The name of the browser key that a new project gets.
pub const DEFAULT_BROWSER_KEY: &str = "Browser key";

/// The mark between the hint and the hash in the stored value of a server key.
const DIGEST_MARK: &str = ":sha256:";

/// The characters at the end of a server key that the stored value keeps as a hint.
const HINT_CHARACTERS: usize = 4;

/// A new key, and its full value. The full value shows one time. For a Mothtrap server key, the
/// database holds only the digest, so this is the only copy of the key.
#[derive(Debug, Clone)]
pub struct CreatedKey {
    pub key: ProjectKey,
    pub value: KeyValue,
}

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
    /// The allowed origins of a browser key. `None` or an empty list allows each origin.
    pub allowed_origins: Sometimes<Option<Vec<String>>>,
}

/// Why `update_key` refused a list of allowed origins. The text is for people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginsError(pub String);

/// Checks a list of allowed origins for the key. Returns the normalized list, or `None` for no
/// list. Only a Mothtrap browser key can have a list (`docs/ingest-v1.md`, section 4).
pub fn check_allowed_origins(
    key: &ProjectKey,
    origins: Option<&[String]>,
) -> Result<Option<Vec<String>>, OriginsError> {
    let list = allowed_origins::normalize_list(origins.unwrap_or_default()).map_err(OriginsError)?;
    if list.is_empty() {
        return Ok(None);
    }
    if !key.is_browser_key() {
        return Err(OriginsError(
            "Only a browser key can have allowed origins. A server key must not go into a browser page.".to_owned(),
        ));
    }
    Ok(Some(list))
}

/// A new value of a Sentry key or a Rollbar token: 32 lowercase hex characters.
pub fn new_public_key() -> laravel::Result<String> {
    random::hex(16)
}

/// A new server key: `mts_` and 32 lowercase hex characters.
pub fn new_server_key() -> laravel::Result<String> {
    Ok(format!("{SERVER_KEY_PREFIX}{}", random::hex(16)?))
}

/// A new browser key: `mtp_` and 32 lowercase hex characters.
pub fn new_browser_key() -> laravel::Result<String> {
    Ok(format!("{BROWSER_KEY_PREFIX}{}", random::hex(16)?))
}

/// The prefix of a server key (`mts_` or `rbs_`) at the start of `text`, or `None`.
pub fn server_prefix(text: &str) -> Option<&'static str> {
    SERVER_KEY_PREFIXES.into_iter().find(|prefix| text.starts_with(prefix))
}

/// The prefix of a browser key (`mtp_` or `rbp_`) at the start of `text`, or `None`.
pub fn browser_prefix(text: &str) -> Option<&'static str> {
    BROWSER_KEY_PREFIXES.into_iter().find(|prefix| text.starts_with(prefix))
}

/// The value that the database stores for a presented server key, or `None` when the text does
/// not have the form of a server key (`^(mt|rb)s_[0-9a-f]{32}$`).
///
/// The value is `<prefix><last 4 characters>:sha256:<SHA-256 of the full key, base64url>`, 59
/// characters. It fits `project_keys.public_key` (`varchar(64)`). The ingest finds a server key
/// with `digest(presented)` and its key cache, which maps `public_key` to the key. A server key
/// has 128 random bits, so it needs no slow hash and no salt. The first 8 characters are the hint
/// that the pages show. They are not a secret. The digest keeps the prefix of the presented key,
/// so the stored digest of an `rbs_` key of v0.4.0 still matches.
pub fn digest(presented: &str) -> Option<KeyValue> {
    let prefix = server_prefix(presented)?;
    let hex = &presented[prefix.len()..];

    if hex.len() != 32 || !hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }

    let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(presented.as_bytes()));
    let hint = &hex[hex.len() - HINT_CHARACTERS..];

    Some(KeyValue::from(format!("{prefix}{hint}{DIGEST_MARK}{hash}")))
}

/// The last characters of the server key that a stored digest names, or `None` for a stored value
/// that is not a digest.
pub fn digest_hint(stored: &str) -> Option<&str> {
    let (head, _) = stored.split_once(DIGEST_MARK)?;

    let prefix = server_prefix(head)?;

    head.strip_prefix(prefix).filter(|hint| hint.len() == HINT_CHARACTERS)
}

/// A new key in the format of the kind and the scope: the value to store and the value to show.
/// A Mothtrap key that is not a browser key gets the format of a server key, because that format
/// is the secret one. The database stores only its digest.
fn new_value(kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<(KeyValue, KeyValue)> {
    let shown = match (kind, scope) {
        (KeyKind::Rustybar, Some(KeyScope::Browser)) => new_browser_key()?,
        (KeyKind::Rustybar, _) => {
            let key = new_server_key()?;
            let stored = digest(&key).ok_or_else(|| laravel::Error::msg("a new server key has the wrong form"))?;

            return Ok((stored, KeyValue::from(key)));
        }
        (KeyKind::Sentry | KeyKind::Rollbar, _) => new_public_key()?,
    };

    Ok((KeyValue::from(shown.clone()), KeyValue::from(shown)))
}

pub async fn create_key(project_id: ProjectId, key: NewKey) -> laravel::Result<CreatedKey> {
    let scope = match key.kind {
        KeyKind::Rollbar | KeyKind::Rustybar => key.scope,
        KeyKind::Sentry => None,
    };
    let (stored, value) = new_value(key.kind, scope)?;

    let key = create!(ProjectKey {
        project_id,
        name: key.name.trim(),
        kind: key.kind,
        public_key: stored,
        scope,
        rate_limit_per_minute: key.rate_limit_per_minute,
    })
    .await?;

    Ok(CreatedKey { key, value })
}

/// Gives a project one Mothtrap server key and one Mothtrap browser key, with no own rate limit.
/// Returns the server key. Its full value shows one time.
pub async fn create_mothtrap_keys(project_id: ProjectId) -> laravel::Result<CreatedKey> {
    let server = create_key(
        project_id,
        NewKey {
            name: DEFAULT_SERVER_KEY.to_owned(),
            kind: KeyKind::Rustybar,
            scope: Some(KeyScope::Server),
            rate_limit_per_minute: None,
        },
    )
    .await?;

    create_key(
        project_id,
        NewKey {
            name: DEFAULT_BROWSER_KEY.to_owned(),
            kind: KeyKind::Rustybar,
            scope: Some(KeyScope::Browser),
            rate_limit_per_minute: None,
        },
    )
    .await?;

    Ok(server)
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

/// Changes the name, the rate limit or the allowed origins, or turns the key on or off (revoke).
/// A list of allowed origins that `check_allowed_origins` refuses is an error.
pub async fn update_key(key: &mut ProjectKey, changes: KeyChanges) -> laravel::Result<()> {
    let origins = match &changes.allowed_origins {
        Sometimes::Present(origins) => Some(
            check_allowed_origins(key, origins.as_deref())
                .map_err(|OriginsError(message)| laravel::Error::msg(message))?,
        ),
        Sometimes::Missing => None,
    };
    let mut builder = key.update();

    if let Some(origins) = origins {
        builder = builder.allowed_origins(origins.map(|list| serde_json::json!(list)));
    }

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

/// Gives the key a new value in the same format, and returns the full new value. It shows one
/// time. The old value stops working within 5 seconds, so each SDK must get the new key, DSN or
/// token.
pub async fn rotate_key(key: &mut ProjectKey) -> laravel::Result<KeyValue> {
    let (public_key, value) = new_value(key.kind, key.scope)?;

    update!(key { public_key }).await?;

    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{
        BROWSER_KEY_PREFIX, SERVER_KEY_PREFIX, digest, digest_hint, new_browser_key, new_public_key, new_server_key,
    };

    /// The form of PROTOCOL.md, section 3: `^(mt|rb)[sp]_[0-9a-f]{32}$`.
    fn has_form(key: &str, prefix: &str) -> bool {
        key.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    }

    #[test]
    fn a_server_key_and_a_browser_key_have_the_protocol_form() {
        let server = new_server_key().unwrap();
        let browser = new_browser_key().unwrap();

        assert_eq!(SERVER_KEY_PREFIX, "mts_");
        assert_eq!(BROWSER_KEY_PREFIX, "mtp_");
        assert!(has_form(&server, "mts_"));
        assert!(has_form(&browser, "mtp_"));
        assert_eq!(server.len(), 36);
        assert_ne!(new_server_key().unwrap(), server);
        assert_ne!(new_browser_key().unwrap(), browser);
    }

    #[test]
    fn a_legacy_key_has_no_prefix() {
        let key = new_public_key().unwrap();

        assert!(has_form(&key, ""));
    }

    #[test]
    fn a_digest_finds_the_same_key_and_holds_no_key() {
        let key = new_server_key().unwrap();
        let stored = digest(&key).unwrap();

        assert_eq!(digest(&key).unwrap(), stored, "the same key gives the same digest");
        assert_ne!(digest(&new_server_key().unwrap()).unwrap(), stored);
        assert_eq!(stored.len(), 59);
        assert!(stored.len() <= 64, "the digest fits project_keys.public_key");
        assert!(stored.starts_with(&format!("mts_{}:sha256:", &key[32..])));
        assert!(
            !stored.contains(&key[4..32]),
            "the digest holds no part of the key but the hint"
        );
        assert_eq!(digest_hint(&stored), Some(&key[32..]));
        assert_eq!(digest_hint(&key), None, "a full key is not a digest");
    }

    #[test]
    fn a_digest_is_the_sha256_of_the_full_key() {
        // printf %s rbs_0123456789abcdef0123456789abcdef | sha256sum | xxd -r -p | base64 | tr '+/' '-_' | tr -d =
        let stored = digest("rbs_0123456789abcdef0123456789abcdef").unwrap();

        assert_eq!(stored.as_str(), format!("rbs_cdef:sha256:{}", known_hash()));
        assert_eq!(digest_hint(&stored), Some("cdef"));
    }

    /// A server key of v0.4.0 keeps its prefix in the digest, so the stored digest still matches.
    #[test]
    fn a_digest_keeps_the_prefix_of_the_key() {
        let old = digest("rbs_0123456789abcdef0123456789abcdef").unwrap();
        let new = digest("mts_0123456789abcdef0123456789abcdef").unwrap();

        assert!(old.starts_with("rbs_cdef:sha256:"));
        assert!(new.starts_with("mts_cdef:sha256:"));
        assert_ne!(old, new, "the hash covers the prefix");
        assert_eq!(digest_hint(&new), Some("cdef"));
    }

    #[test]
    fn only_a_server_key_has_a_digest() {
        for text in [
            "",
            "rbs_",
            "mts_",
            "rbp_0123456789abcdef0123456789abcdef",
            "mtp_0123456789abcdef0123456789abcdef",
            "mts_0123456789ABCDEF0123456789abcdef",
            "xxs_0123456789abcdef0123456789abcdef",
            "rbs_0123456789ABCDEF0123456789abcdef",
            "rbs_0123456789abcdef0123456789abcde",
            "rbs_0123456789abcdef0123456789abcdef0",
            "0123456789abcdef0123456789abcdef",
            "rbs_cdef:sha256:AAAA",
        ] {
            assert!(digest(text).is_none(), "{text:?}");
        }
    }

    /// The base64url SHA-256 of `rbs_0123456789abcdef0123456789abcdef`, from the shell command
    /// in the test above.
    fn known_hash() -> &'static str {
        "M7YnO8Eb3bFjMf0Nsl_SxICs_Igij7OaFB346wzKXp8"
    }
}
