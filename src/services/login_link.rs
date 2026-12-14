//! One-time login links for the CLI. `rustybar:install` and `rustybar:demo` print one, so the
//! owner can log in with no password.
//!
//! The URL is `/login/link/{user}/{nonce}?expires=..&signature=..`. The signature is relative, as
//! Laravel `URL::temporarySignedRoute(.., absolute: false)` makes it: HMAC-SHA256 with the
//! `APP_KEY` string over the path and the query without the signature. So the person can open the
//! same path on another trusted host name, for example `localhost`. The cache keeps the nonce with
//! the user id for 15 minutes. The first visit removes it, so the link works one time.

use hmac::{Hmac, KeyInit, Mac};
use laravel::cache;
use laravel::prelude::*;
use sha2::Sha256;

use crate::models::User;
use crate::services::two_factor::random_alphanumeric;

/// How long a link works.
pub const MINUTES: i64 = 15;

const CACHE_PREFIX: &str = "rustybar:login-link:";

/// Makes a link for the user, on `APP_URL`.
pub async fn create(user: &User) -> laravel::Result<String> {
    create_for(user, MINUTES).await
}

/// Makes a link that works for `minutes`. The e2e seed uses a longer time than [`MINUTES`],
/// because the suite runs for more than 15 minutes.
pub async fn create_for(user: &User, minutes: i64) -> laravel::Result<String> {
    let nonce = random_alphanumeric(40)?;
    let expires = laravel::now().timestamp().as_second() + minutes * 60;

    cache::put(&format!("{CACHE_PREFIX}{nonce}"), user.id, minutes.minutes()).await?;

    let path = format!("/login/link/{}/{nonce}?expires={expires}", user.id);
    let key = laravel::config().app.key.clone().unwrap_or_default();
    let signature = sign(key.as_bytes(), &path);
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();

    Ok(format!("{app_url}{path}&signature={signature}"))
}

/// Whether the path and the query of a visit carry a valid signature that has not expired. The
/// query must have exactly one `expires` and one `signature`, and nothing else.
pub fn has_valid_signature(path: &str, query: Option<&str>) -> bool {
    let mut expires = Vec::new();
    let mut signatures = Vec::new();

    for part in query.unwrap_or_default().split('&') {
        match part.split_once('=') {
            Some(("expires", value)) => expires.push(value),
            Some(("signature", value)) => signatures.push(value),
            _ => return false,
        }
    }

    let ([expires], [signature]) = (expires.as_slice(), signatures.as_slice()) else {
        return false;
    };
    let Ok(expires_at) = expires.parse::<i64>() else {
        return false;
    };
    let Ok(signature) = ::hex::decode(signature) else {
        return false;
    };

    let payload = format!("{path}?expires={expires}");
    let config = laravel::config();
    let correct = config
        .app
        .key
        .iter()
        .chain(&config.app.previous_keys)
        .filter(|key| !key.is_empty())
        .any(|key| verify(key.as_bytes(), &payload, &signature));

    correct && laravel::now().timestamp().as_second() <= expires_at
}

/// Removes the nonce and returns its user when the nonce was stored for `user_id`. Only the
/// request whose delete removes the nonce gets the user, so two parallel visits cannot both log
/// in.
pub async fn consume(user_id: i64, nonce: &str) -> laravel::Result<Option<User>> {
    let key = format!("{CACHE_PREFIX}{nonce}");
    let Some(stored) = cache::get::<i64>(&key).await? else {
        return Ok(None);
    };

    if !cache::forget(&key).await? || stored != user_id {
        return Ok(None);
    }

    User::find(user_id).await
}

fn sign(key: &[u8], payload: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(payload.as_bytes());

    ::hex::encode(mac.finalize().into_bytes())
}

/// Checks a signature in constant time.
fn verify(key: &[u8], payload: &str, signature: &[u8]) -> bool {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(payload.as_bytes());

    mac.verify_slice(signature).is_ok()
}
