//! The login page, the login and the logout.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest, invalid};

use crate::http::handlers::dashboard;
use crate::models::User;
use crate::services::sso;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
    #[serde(default)]
    pub remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create(session: Session) -> Page {
    inertia::render(
        "auth/Login",
        props! {
            canResetPassword => true,
            status => session.get::<String>("status"),
        },
    )
}

const WRONG: &str = "These credentials do not match our records.";

/// The logins with a wrong password for one email from all addresses each hour, so that many
/// addresses cannot try passwords for one account.
const EMAIL_LIMIT: Limit = Limit::per_hour(20);

/// Logs the user in. Five wrong passwords for one email and one address lock the form for a minute:
/// this is the limit of `Auth::validate`, and an IPv6 address counts with its /64 network. After
/// twenty wrong passwords for one email from any address, the form takes one more every 3 minutes.
/// A user with two-factor authentication goes to the challenge, and nobody is logged in yet.
///
/// The login counts before the password check, in one atomic step, so parallel logins cannot pass
/// the limit together. A refused login does not make the lock longer. The right password clears
/// the count.
///
/// With single sign-on, only an instance owner can use a password. The correct password of another
/// user gets the answer and the limits of a wrong one, so the form does not tell who has an account.
pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let email_key = format!("login-email:{}", login.email);

    if let Err(lockout) = rate_limit::attempt(&email_key, EMAIL_LIMIT).await? {
        let seconds = lockout.retry_after().as_secs().max(1);

        invalid!(email => format!("Too many login attempts. Please try again in {seconds} seconds."));
    }

    let checked = auth.validate(&login.email, &login.password).await;
    let found = checked.map_err(lockout_as_invalid_input)?;
    let Some(user) = found.filter(sso::can_use_password) else {
        invalid!(email => if sso::is_on() { sso::OWNER_ONLY } else { WRONG });
    };

    rate_limit::clear(&email_key).await?;

    if user.has_enabled_two_factor_authentication() {
        let session = login.request().session()?;
        session.put("login.id", user.id);
        session.put("login.remember", login.remember);

        return Ok(Redirect::to("/two-factor-challenge"));
    }

    auth.login(&user).remember(login.remember).await?;

    Ok(Redirect::intended(dashboard::show, ()))
}

/// `Auth::validate` answers a lockout with 429. Mothtrap answers each refused login with 422, the
/// status of [`InvalidInput`], with the same message on the email.
fn lockout_as_invalid_input(error: laravel::Error) -> laravel::Error {
    match error.downcast_ref::<InvalidInput>() {
        Some(lockout) => lockout.clone().into(),
        None => error,
    }
}

/// Logs the user out and clears the Inertia history of the browser.
pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/"))
}
