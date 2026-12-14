//! The forgot-password page and the reset page, as Fortify serves them in the PHP app.
//!
//! The framework keeps the reset tokens in the cache store. A link works one time, for 60
//! minutes, and only the newest link of a user works. The answer to a request is the same for
//! each email, so it does not show who has an account.

use laravel::auth::Passwords;
use laravel::cache;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::User;
use crate::services::password_rules;

pub const LINK_SENT: &str = "We have emailed your password reset link.";

pub const RESET_DONE: &str = "Your password has been reset.";

const WAIT: &str = "Please wait before retrying.";

/// One request for each email in this time. The framework sends nothing in the same window.
const RESEND_SECONDS: i64 = 60;

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required)]
    pub token: String,
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

#[laravel::query]
pub struct ResetQuery {
    pub email: Option<String>,
}

/// `GET /forgot-password`.
pub async fn create(session: Session) -> Page {
    inertia::render(
        "auth/ForgotPassword",
        props! { status => session.get::<String>("status") },
    )
}

/// `POST /forgot-password`. A second request for one email within 60 seconds gets an error on
/// `email`, for an unknown email too, so the answer does not show who has an account.
pub async fn store(passwords: Passwords<User>, Valid(form): Valid<ForgotPassword>) -> laravel::Result<Redirect> {
    let throttle = format!("rustybar:password-reset-request:{}", form.email);

    if !cache::add(&throttle, true, RESEND_SECONDS.seconds()).await? {
        invalid!(email => WAIT);
    }

    passwords.send_reset_link(&form.email).await?;

    Ok(Redirect::back().with("status", LINK_SENT))
}

/// `GET /reset-password/{token}`: the form for a new password.
#[laravel::auth::page(reset_password)]
pub async fn edit(Params(token): Params<String>, Query(query): Query<ResetQuery>) -> Page {
    inertia::render(
        "auth/ResetPassword",
        props! {
            email => query.email,
            token,
            passwordRules => password_rules::for_password_managers(),
        },
    )
}

/// `POST /reset-password`. A wrong token is an error on `email`. The new password logs the user
/// out of each other session. The user logs in on the login page.
pub async fn update(passwords: Passwords<User>, Valid(form): Valid<ResetPassword>) -> laravel::Result<Redirect> {
    passwords.reset(&form.email, &form.token, &form.password).await?;

    Ok(Redirect::to("/login").with("status", RESET_DONE))
}
