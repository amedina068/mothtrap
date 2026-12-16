//! The login page, the login and the logout.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::dashboard;
use crate::models::User;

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

/// The wrong passwords for one email and one IP address each minute.
const ADDRESS_LIMIT: Limit = Limit::per_minute(5);
/// The wrong passwords for one email from all addresses each hour, so that many addresses cannot
/// try passwords for one account.
const EMAIL_LIMIT: Limit = Limit::per_hour(20);

/// Logs the user in. Five wrong passwords for one email and IP lock the form for a minute. Twenty
/// wrong passwords for one email from any address lock it for the rest of the hour. A user with
/// two-factor authentication goes to the challenge, and nobody is logged in yet.
pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let limits = [
        (format!("login:{}|{}", login.email, login.request().ip()), ADDRESS_LIMIT),
        (format!("login-email:{}", login.email), EMAIL_LIMIT),
    ];

    for (key, limit) in &limits {
        if let Err(lockout) = rate_limit::check(key, *limit).await? {
            let seconds = lockout.retry_after().as_secs().max(1);

            invalid!(email => format!("Too many login attempts. Please try again in {seconds} seconds."));
        }
    }

    let Some(user) = auth.validate(&login.email, &login.password).await? else {
        for (key, limit) in &limits {
            rate_limit::hit(key, *limit).await?;
        }

        invalid!(email => "These credentials do not match our records.");
    };

    for (key, _) in &limits {
        rate_limit::clear(key).await?;
    }

    if user.has_enabled_two_factor_authentication() {
        let session = login.request().session()?;
        session.put("login.id", user.id);
        session.put("login.remember", login.remember);

        return Ok(Redirect::to("/two-factor-challenge"));
    }

    auth.login(&user).remember(login.remember).await?;

    Ok(Redirect::intended(dashboard::show, ()))
}

/// Logs the user out and clears the Inertia history of the browser.
pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/"))
}
