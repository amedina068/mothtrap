//! The limit of the password checks of a logged-in user, so that a person with a stolen session
//! cannot try passwords.

use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::InvalidInput;

use crate::models::User;

/// All the pages that ask for the current password share this count.
const LIMIT: Limit = Limit::per_minute(6);

/// Counts one password check of the user, from any address. Call it before the check, because it
/// counts in one atomic step.
///
/// # Errors
///
/// Over the limit, the error is on `field`, the password field of the form. A browser goes back to
/// the form, and a JSON client gets the status 429.
pub async fn count(user: &User, field: &str) -> laravel::Result<()> {
    let Err(lockout) = rate_limit::attempt(&format!("password-check:{}", user.id), LIMIT).await? else {
        return Ok(());
    };
    let seconds = lockout.retry_after().as_millis().div_ceil(1000).max(1);
    let unit = if seconds == 1 { "second" } else { "seconds" };
    let message = format!("Too many password attempts. Please try again in {seconds} {unit}.");

    Err(laravel::Error::new(
        StatusCode::TOO_MANY_REQUESTS,
        InvalidInput::new().with(field, message),
    ))
}
