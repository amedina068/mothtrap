//! The two-factor writes: enable, confirm, disable, new recovery codes, and the checks of a
//! login code or a recovery code.
//!
//! A setup is pending while the user has a secret and no `two_factor_confirmed_at`. Two-factor
//! authentication is on only after the user confirms a code from the app.
//!
//! Two windows of one user can write at the same time. `update!(user { .. })` writes only the columns
//! that differ from the loaded user, so the writes of a setup are queries with a condition.

use laravel::cache;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;

use crate::models::{User, UserId};
use crate::services::two_factor;
use crate::support::{crypto, transaction};

/// The error of a wrong code in the setup dialog and in the challenge.
pub const INVALID_CODE: &str = "The provided two factor authentication code was invalid.";

/// The error of the confirm step when another window replaced or ended the setup.
pub const SETUP_CHANGED: &str = "Another window changed this setup. Go back and scan the QR code again.";

/// The error of the confirm step when another window turned two-factor authentication on.
pub const ALREADY_ON: &str = "Two-factor authentication is already on. Another window turned it on. Close this window.";

/// The form name of the confirm step in the setup dialog. Its errors go under this key, as the
/// Fortify error bag in the PHP app.
pub const CONFIRM_FORM: &str = "confirmTwoFactorAuthentication";

/// How long the cache keeps the last accepted step. A code is valid for 3 steps (90 seconds).
const REPLAY_MINUTES: i64 = 5;

/// Starts a setup: a new secret and new recovery codes. It replaces a pending setup. It changes
/// nothing for a user who confirmed two-factor authentication, also in another window.
pub async fn enable(user: &mut User) -> laravel::Result<()> {
    if user.has_enabled_two_factor_authentication() {
        return Ok(());
    }

    let secret = two_factor::encrypt(&two_factor::generate_secret()?)?;
    let codes = two_factor::encrypt_recovery_codes(&two_factor::generate_recovery_codes()?)?;

    // Before, a parallel request could leave a confirmation with no secret. That is not a setup.
    let off = User::two_factor_confirmed_at.is_null() | User::two_factor_secret.is_null();

    update!(User::query().filter(User::id.eq(user.id) & off) {
        two_factor_secret: Some(secret),
        two_factor_recovery_codes: Some(codes),
        two_factor_confirmed_at: None::<Timestamp>,
    })
    .await?;

    reload(user).await
}

async fn reload(user: &mut User) -> laravel::Result<()> {
    *user = User::find_or_fail(user.id).await?;

    Ok(())
}

/// The session key of the last page load with no confirmed two-factor authentication.
const EMPTY_AT: &str = "two_factor_empty_at";

/// The session key of the first page load of a pending setup.
const CONFIRMING_AT: &str = "two_factor_confirming_at";

/// The error of a wrong code in the confirm step. The app does not keep the code itself as old
/// input (see `dont_flash` in `src/app.rs`), so the error marks the page load after a wrong code.
const WRONG_CODE: &str = "errors.confirmTwoFactorAuthentication.code";

/// Ends a setup that the user did not confirm, as Fortify `ensureStateIsValid()` does when the
/// security page loads. The page load right after the enable request keeps the setup and marks
/// its time, so the dialog can read the QR code. A later page load ends the setup, except the
/// load after a wrong code, which has the error of the code.
pub async fn ensure_state_is_valid(user: &mut User, session: &Session) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    let pending = user.two_factor_secret.is_some() && user.two_factor_confirmed_at.is_none();

    if !user.has_enabled_two_factor_authentication() {
        session.put(EMPTY_AT, now);
    }

    if pending && session.has(EMPTY_AT) && session.get::<i64>(CONFIRMING_AT).is_none() {
        session.put(CONFIRMING_AT, now);
    }

    let never_finished = !session.has(WRONG_CODE)
        && user.two_factor_confirmed_at.is_none()
        && session.get::<i64>(CONFIRMING_AT).unwrap_or(0) != now;

    if never_finished {
        // Fortify `DisableTwoFactorAuthentication` writes only when there is something to clear.
        if user.two_factor_secret.is_some() || user.two_factor_recovery_codes.is_some() {
            end_setup(user).await?;
        }
        session.put(EMPTY_AT, now);
        session.forget(CONFIRMING_AT);
    }

    Ok(())
}

/// Removes the pending setup of the loaded user. A setup that another window confirmed or started
/// after the load stays, and `user` then has the values of the row.
async fn end_setup(user: &mut User) -> laravel::Result<()> {
    let same_secret = match &user.two_factor_secret {
        Some(secret) => User::two_factor_secret.eq(secret),
        None => User::two_factor_secret.is_null(),
    };

    update!(User::query().filter(User::id.eq(user.id) & User::two_factor_confirmed_at.is_null() & same_secret) {
        two_factor_secret: None::<String>,
        two_factor_recovery_codes: None::<String>,
    })
    .await?;

    reload(user).await
}

/// Confirms a pending setup with a code from the app and returns the recovery codes, so the page
/// can show them one time. A wrong code, or no pending setup, is an error on `code`. The write
/// confirms only the secret that made the code.
pub async fn confirm(user: &mut User, code: Option<&str>) -> laravel::Result<Vec<String>> {
    if user.has_enabled_two_factor_authentication() {
        return Err(confirm_error(ALREADY_ON));
    }

    let Some(secret) = user.two_factor_secret.clone() else {
        return Err(confirm_error(INVALID_CODE));
    };

    if !verify_code(user, code.unwrap_or_default()).await? {
        return Err(confirm_error(INVALID_CODE));
    }

    let confirmed = update!(User::query().filter(
        User::id.eq(user.id) & User::two_factor_secret.eq(&secret) & User::two_factor_confirmed_at.is_null()
    ) {
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;
    reload(user).await?;

    if confirmed == 0 {
        return Err(confirm_error(if user.has_enabled_two_factor_authentication() {
            ALREADY_ON
        } else {
            SETUP_CHANGED
        }));
    }

    recovery_codes(user)
}

fn confirm_error(message: &'static str) -> laravel::Error {
    InvalidInput::new().with("code", message).for_form(CONFIRM_FORM).into()
}

/// Turns two-factor authentication off and removes the secret and the recovery codes. It always
/// writes the three columns, because another window can write them after the load.
pub async fn disable(user: &mut User) -> laravel::Result<()> {
    update!(User::query().filter(User::id.eq(user.id)) {
        two_factor_secret: None::<String>,
        two_factor_recovery_codes: None::<String>,
        two_factor_confirmed_at: None::<Timestamp>,
    })
    .await?;

    user.two_factor_secret = None;
    user.two_factor_recovery_codes = None;
    user.two_factor_confirmed_at = None;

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
    let secret = match secret(user) {
        Ok(Some(secret)) => secret,
        Ok(None) => return Ok(false),
        Err(error) => {
            tracing::warn!(user_id = user.id.get(), %error, "The two-factor secret of the user does not decrypt.");
            return Ok(false);
        }
    };
    let Some(step) = two_factor::matching_step(&secret, code, two_factor::current_step()) else {
        return Ok(false);
    };

    let last_key = format!("mothtrap:two-factor:last-step:{}", user.id);
    let last = cache::get::<i64>(&last_key).await?;

    if last.is_some_and(|last| step <= last) {
        return Ok(false);
    }

    let claim = format!("mothtrap:two-factor:step:{}:{step}", user.id);
    if !cache::add(&claim, true, REPLAY_MINUTES.minutes()).await? {
        return Ok(false);
    }

    cache::put(&last_key, last.unwrap_or(step).max(step), REPLAY_MINUTES.minutes()).await?;

    Ok(true)
}

/// Spends a recovery code: it finds the code, compares it in constant time and replaces it with
/// a new code. The read and the write run in one transaction with the user row locked, so two
/// parallel requests cannot spend one code twice. Returns whether the code was valid.
pub async fn use_recovery_code(user_id: UserId, code: &str) -> laravel::Result<bool> {
    let code = code.trim().to_owned();
    if code.is_empty() {
        return Ok(false);
    }

    transaction::write(async move |_| {
        let Some(mut user) = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(false);
        };
        let mut codes = match recovery_codes(&user) {
            Ok(codes) => codes,
            Err(error) => {
                tracing::warn!(user_id = user_id.get(), %error, "The recovery codes of the user do not decrypt.");
                return Ok(false);
            }
        };

        let mut found = None;
        for (index, stored) in codes.iter().enumerate() {
            if crypto::constant_time_eq(stored.as_bytes(), code.as_bytes()) {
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
