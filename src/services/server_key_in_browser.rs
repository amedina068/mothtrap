//! The last `server_key_in_browser` refusal of each Mothtrap server key.
//!
//! A server key is a secret for the back end. When a request with a server key has an `Origin`
//! header, the key is in a browser page, and each visitor of the page can copy it. The v1 route
//! refuses the request with `403 server_key_in_browser`. The ingest keeps the time of the last
//! refusal of each key in memory (`ingest::server_key_use`), and writes it to the app cache at
//! most one time each minute. The Keys page reads the cache and tells the user to rotate the key.
//!
//! The record holds the stored value of the key (its digest). A rotate gives the key a new
//! digest, so the record of the old value does not show after a rotate.

use laravel::cache;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{KeyKind, KeyScope, ProjectKey};
use crate::support::utc;

/// The start of the cache key. The id of the key follows it.
pub const CACHE_PREFIX: &str = "mothtrap:server-key-in-browser:";

/// The days that the cache keeps a record. A rotate hides the record before that time.
const KEEP_DAYS: i64 = 365;

/// The last refusal of one server key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserUse {
    /// The stored value of the key at the time of the refusal: the digest, never the key.
    pub key: String,
    /// The Unix time of the refusal, in seconds.
    pub at: i64,
}

/// The cache key of the record of one key.
pub fn cache_key(key_id: i64) -> String {
    format!("{CACHE_PREFIX}{key_id}")
}

/// Writes the record of one key.
pub async fn put(key_id: i64, record: &BrowserUse) -> laravel::Result<()> {
    cache::put(&cache_key(key_id), record.clone(), KEEP_DAYS.days()).await?;

    Ok(())
}

/// The time of the last refusal of the current value of a server key, in the page format. It is
/// `None` for another kind of key, for a key with no refusal, and after a rotate of the key. A
/// cache error reads as no refusal.
pub async fn last_use(key: &ProjectKey) -> Option<String> {
    if key.kind != KeyKind::Rustybar || key.scope != Some(KeyScope::Server) {
        return None;
    }
    let record: BrowserUse = cache::get(&cache_key(key.id)).await.ok().flatten()?;

    shown_time(&record, key.public_key.as_str())
}

/// The time of the record in the page format, when the record is for the stored value `stored`.
fn shown_time(record: &BrowserUse, stored: &str) -> Option<String> {
    if record.key != stored {
        return None;
    }

    Timestamp::from_second(record.at).ok().map(utc::iso)
}

#[cfg(test)]
mod tests {
    use super::{BrowserUse, shown_time};

    #[test]
    fn a_record_shows_only_for_the_same_key_value() {
        let record = BrowserUse {
            key: "rbs_abcd:sha256:digest".into(),
            at: 1_797_069_600,
        };

        assert_eq!(
            shown_time(&record, "rbs_abcd:sha256:digest").as_deref(),
            Some("2026-12-12T10:00:00Z")
        );
        // A rotate gives the key a new stored value.
        assert_eq!(shown_time(&record, "rbs_ef01:sha256:other"), None);
    }
}
