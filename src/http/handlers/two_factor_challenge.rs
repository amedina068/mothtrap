//! The two-factor challenge after a correct password (or a login link) of a user with two-factor
//! authentication. The session keeps the user id in `login.id` until the right code arrives.

use laravel::auth::Auth;
use laravel::http::IntoResponse;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::actions::two_factor;
use crate::http::handlers::dashboard;
use crate::models::User;
use crate::services::password_confirmation;

const INVALID_RECOVERY_CODE: &str = "The provided two factor recovery code was invalid.";

/// The wrong codes of one user each hour. Then only a recovery code works until the hour ends,
/// so a stolen password plus many sessions cannot try all codes.
const CODE_FAILURES: Limit = Limit::per_hour(20);

#[laravel::input]
#[validate(anyone)]
pub struct Challenge {
    pub code: Option<String>,
    pub recovery_code: Option<String>,
}

/// `GET /two-factor-challenge`. Without a pending challenge, the visitor goes to the login page.
pub async fn create(session: Session) -> laravel::Result<Response> {
    if challenged_user(&session).await?.is_none() {
        return Ok(Redirect::to("/login").into_response());
    }

    Ok(inertia::render("auth/TwoFactorChallenge", props! {}).into_response())
}

/// `POST /two-factor-challenge`. Five tries a minute for each challenged user, also tries with a
/// correct code. After 20 wrong codes in an hour, only a recovery code works until the hour ends.
/// A right code or an unused recovery code logs the user in with a new session id.
pub async fn store(auth: Auth<User>, form: ValidRequest<Challenge>) -> laravel::Result<Response> {
    let session = form.request().session()?.clone();
    let Some(user) = challenged_user(&session).await? else {
        return Ok(Redirect::to("/login").into_response());
    };

    rate_limit::attempt(&format!("rustybar:two-factor:{}", user.id), Limit::per_minute(5)).await??;

    let recovery_code = form.recovery_code.as_deref().filter(|code| !code.trim().is_empty());

    if let Some(recovery_code) = recovery_code {
        if !two_factor::use_recovery_code(user.id, recovery_code).await? {
            invalid!(recovery_code => INVALID_RECOVERY_CODE);
        }
    } else {
        let failures = format!("rustybar:two-factor-failures:{}", user.id);

        if let Err(lockout) = rate_limit::check(&failures, CODE_FAILURES).await? {
            let minutes = lockout.retry_after().as_secs().div_ceil(60).max(1);

            invalid!(code => format!(
                "Too many wrong codes. Use a recovery code, or try a code again in {minutes} minutes."
            ));
        }

        if !two_factor::verify_code(&user, form.code.as_deref().unwrap_or_default()).await? {
            rate_limit::hit(&failures, CODE_FAILURES).await?;

            invalid!(code => two_factor::INVALID_CODE);
        }
    }

    let remember = session.get::<bool>("login.remember").unwrap_or(false);
    session.forget("login.id");
    session.forget("login.remember");
    password_confirmation::forget(&session);

    auth.login(&user).remember(remember).await?;

    Ok(Redirect::intended(dashboard::show, ()).into_response())
}

/// The user of the pending challenge. Only a user with confirmed two-factor authentication can
/// have a challenge.
async fn challenged_user(session: &Session) -> laravel::Result<Option<User>> {
    let Some(id) = session.get::<i64>("login.id") else {
        return Ok(None);
    };

    Ok(User::find(id)
        .await?
        .filter(User::has_enabled_two_factor_authentication))
}
