//! Replaces each rustybar server key in clear text with its digest. The migration
//! `2026_12_17_000100_add_rustybar_keys_to_projects` wrote the server keys in clear text. From now
//! on, the database holds only the digest of a server key, and the full key shows one time when
//! it is new.
//!
//! The digest is `rbs_<last 4 characters>:sha256:<SHA-256 of the full key, base64url>`. It is a
//! copy of `actions::project_keys::digest` at the time of this migration. A migration must not
//! change when the app code changes. Nobody saw these keys before v0.4.0, so the Keys page asks the
//! owner to rotate the key to see a new value.
//!
//! The migration changes values only. It changes no column, so `EXPECTED_MIGRATION` in
//! src/ingest/store/schema.rs does not change. A value that is a digest already stays, so a second
//! run changes nothing.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, civil, tz};
use sha2::{Digest as _, Sha256};

#[derive(db::FromRow)]
struct ServerKey {
    id: i64,
    #[db(rename = "public_key")]
    value: String,
}

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let now = now();
    let keys = db::query!(
        tx,
        "SELECT id, public_key FROM project_keys WHERE kind = 'rustybar' AND scope = 'server' ORDER BY id"
    )
    .select_as::<ServerKey>()
    .await?;

    for key in keys {
        let Some(digest) = digest(&key.value) else {
            continue;
        };
        let id = key.id;

        db::query!(
            tx,
            "UPDATE project_keys SET public_key = {digest}, updated_at = {now} WHERE id = {id}"
        )
        .update()
        .await?;
    }

    Ok(())
}

/// The digest of a server key in clear text, or `None` for a value that has another form, for
/// example a digest.
fn digest(value: &str) -> Option<String> {
    let hex = value.strip_prefix("rbs_")?;

    if hex.len() != 32 || !hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }

    let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()));

    Some(format!("rbs_{}:sha256:{hash}", &hex[28..]))
}

/// The current time in UTC with no fraction of a second, in the format of the other key rows.
fn now() -> civil::DateTime {
    let now = laravel::now().timestamp();

    tz::Offset::UTC.to_datetime(Timestamp::from_second(now.as_second()).unwrap_or(now))
}
