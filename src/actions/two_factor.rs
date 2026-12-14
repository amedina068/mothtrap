//! The two-factor writes: enable, confirm, disable, new recovery codes, and the checks of a
//! login code or a recovery code.
//!
//! A setup is pending while the user has a secret and no `two_factor_confirmed_at`. Two-factor
//! authentication is on only after the user confirms a code from the app.

use laravel::cache;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;

use crate::models::User;
use crate::services::two_factor;

/// The error of a wrong code in the setup dialog and in the challenge.
pub const INVALID_CODE: &str = "The provided two factor authentication code was invalid.";

/// The form name of the confirm step in the setup dialog. Its errors go under this key, as the
/// Fortify error bag in the PHP app.
pub const CONFIRM_FORM: &str = "confirmTwoFactorAuthentication";

/// How long the cache keeps the last accepted step. A code is valid for 3 steps (90 seconds).
const REPLAY_MINUTES: i64 = 5;

/// Starts a setup: a new secret and new recovery codes. It replaces a pending setup. It changes
/// nothing for a user who confirmed two-factor authentication.
pub async fn enable(user: &mut User) -> laravel::Result<()> {
    if user.two_factor_confirmed_at.is_some() {
        return Ok(());
    }

    let secret = two_factor::encrypt(&two_factor::generate_secret()?)?;
    let codes = two_factor::encrypt_recovery_codes(&two_factor::generate_recovery_codes()?)?;

    update!(user {
        two_factor_secret: Some(secret),
        two_factor_recovery_codes: Some(codes),
        two_factor_confirmed_at: None::<Timestamp>,
    })
    .await?;

    Ok(())
}

/// Ends a setup that the user did not confirm, as Fortify `ensureStateIsValid()` does when the
/// security page loads.
pub async fn clear_pending_setup(user: &mut User) -> laravel::Result<()> {
    if user.two_factor_secret.is_some() && user.two_factor_confirmed_at.is_none() {
        disable(user).await?;
    }

    Ok(())
}

/// Confirms a pending setup with a code from the app and returns the recovery codes, so the page
/// can show them one time. A wrong code, or no pending setup, is an error on `code`.
pub async fn confirm(user: &mut User, code: Option<&str>) -> laravel::Result<Vec<String>> {
    let pending = user.two_factor_secret.is_some() && user.two_factor_confirmed_at.is_none();

    if !pending || !verify_code(user, code.unwrap_or_default()).await? {
        return Err(InvalidInput::new()
            .with("code", INVALID_CODE)
            .for_form(CONFIRM_FORM)
            .into());
    }

    update!(user {
        two_factor_confirmed_at: laravel::now()
    })
    .await?;

    recovery_codes(user)
}

/// Turns two-factor authentication off and removes the secret and the recovery codes.
pub async fn disable(user: &mut User) -> laravel::Result<()> {
    update!(user {
        two_factor_secret: None::<String>,
        two_factor_recovery_codes: None::<String>,
        two_factor_confirmed_at: None::<Timestamp>,
    })
    .await?;

    Ok(())
}

/// Replaces the recovery codes and returns the new codes. Answers 404 when the user has no
/// secret.
pub async fn regenerate_recovery_codes(user: &mut User) -> laravel::Result<Vec<String>> {
    if user.two_factor_secret.is_none() {
        laravel::abort!(404);
    }

    let codes = two_factor::generate_recovery_codes()?;
    let encrypted = two_factor::encrypt_recovery_codes(&codes)?;
    update!(user {
        two_factor_recovery_codes: Some(encrypted)
    })
    .await?;

    Ok(codes)
}

/// The recovery codes of the user. An empty list when the user has none.
pub fn recovery_codes(user: &User) -> laravel::Result<Vec<String>> {
    user.two_factor_recovery_codes
        .as_deref()
        .map_or(Ok(Vec::new()), two_factor::decrypt_recovery_codes)
}

/// The plain secret of the user, if any.
pub fn secret(user: &User) -> laravel::Result<Option<String>> {
    user.two_factor_secret.as_deref().map(two_factor::decrypt).transpose()
}

/// Whether `code` is the current code of the user's secret, one step before or one step after.
///
/// A code works one time. The cache keeps the last accepted step of each user, and a step less
/// than or equal to it fails. The claim of a step is atomic (`cache::add`), so two parallel
/// requests with one code cannot both pass. A secret that does not decrypt fails every code.
pub async fn verify_code(user: &User, code: &str) -> laravel::Result<bool> {
    let Ok(Some(secret)) = secret(user) else {
        return Ok(false);
    };
    let Some(step) = two_factor::matching_step(&secret, code, two_factor::current_step()) else {
        return Ok(false);
    };

    let last_key = format!("rustybar:two-factor:last-step:{}", user.id);
    let last = cache::get::<i64>(&last_key).await?;

    if last.is_some_and(|last| step <= last) {
        return Ok(false);
    }

    let claim = format!("rustybar:two-factor:step:{}:{step}", user.id);
    if !cache::add(&claim, true, REPLAY_MINUTES.minutes()).await? {
        return Ok(false);
    }

    cache::put(&last_key, last.unwrap_or(step).max(step), REPLAY_MINUTES.minutes()).await?;

    Ok(true)
}

/// Spends a recovery code: it finds the code, compares it in constant time and replaces it with
/// a new code. The read and the write run in one transaction with the user row locked, so two
/// parallel requests cannot spend one code twice. Returns whether the code was valid.
pub async fn use_recovery_code(user_id: i64, code: &str) -> laravel::Result<bool> {
    let code = code.trim().to_owned();
    if code.is_empty() {
        return Ok(false);
    }

    db::transaction_with_attempts(3, async move |_| {
        let Some(mut user) = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(false);
        };
        let Ok(mut codes) = recovery_codes(&user) else {
            return Ok(false);
        };

        let mut found = None;
        for (index, stored) in codes.iter().enumerate() {
            if two_factor::constant_time_eq(stored.as_bytes(), code.as_bytes()) {
                found = Some(index);
            }
        }
        let Some(index) = found else {
            return Ok(false);
        };

        codes[index] = two_factor::generate_recovery_code()?;
        let encrypted = two_factor::encrypt_recovery_codes(&codes)?;
        update!(user {
            two_factor_recovery_codes: Some(encrypted)
        })
        .await?;

        Ok(true)
    })
    .await
}
