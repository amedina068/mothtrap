//! The forgot-password page and the reset page, as Fortify serves them in the PHP app.
//!
//! The framework keeps the reset tokens in the cache store. A link works one time, for 60
//! minutes, and only the newest link of a user works. The answer to a request is the same for
//! each email, so it does not show who has an account.
//!
//! A server that sends no email makes no link here. The page shows the command that makes one.

use laravel::auth::{Passwords, ResetPasswordEmail};
use laravel::cache;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::mail;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::device_authorizations;
use crate::http::handlers::session;
use crate::models::User;
use crate::services::mcp_connect::container;
use crate::services::{api_tokens, app_url, mail_health, password_rules, sso};

pub const LINK_SENT: &str = "We have emailed your password reset link.";

/// With single sign-on, the answer says who gets a link. It does not say that Mothtrap sent an
/// email, because most people get none.
const OWNERS_ONLY: &str =
    "Only an instance owner gets a reset link by email. Each other user logs in with single sign-on.";

pub const RESET_DONE: &str = "Your password has been reset.";

/// The command that makes a reset link with no email.
fn reset_command() -> String {
    format!("docker exec {} mothtrap user:password you@example.com", container())
}

/// The text of the framework for a wrong token.
const WRONG_TOKEN: &str = "This password reset token is invalid.";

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
    #[validate(required, password)]
    pub password: Password,
}

#[laravel::query]
pub struct ResetQuery {
    pub email: Option<String>,
}

/// `GET /forgot-password`. `command` is null when the server sends email.
pub async fn create(session: Session) -> Page {
    inertia::render(
        "auth/ForgotPassword",
        props! {
            status => session.get::<String>("status"),
            command => (!mail_health::sends()).then(reset_command),
            ownerOnly => sso::is_on(),
        },
    )
}

/// `POST /forgot-password`. A second request for one email within 60 seconds gets an error on
/// `email`, for an unknown email too, so the answer does not show who has an account.
pub async fn store(passwords: Passwords<User>, Valid(form): Valid<ForgotPassword>) -> laravel::Result<Redirect> {
    // The page then shows the command, and not a message about an email that nobody gets.
    if !mail_health::sends() {
        return Ok(Redirect::back());
    }

    let throttle = format!("mothtrap:password-reset-request:{}", form.email);

    if !cache::add(&throttle, true, RESEND_SECONDS.seconds()).await? {
        invalid!(email => WAIT);
    }

    // The link uses APP_URL, never the host of the request (N6).
    let email = form.email.clone();
    passwords
        .send_reset_link_with(&form.email, async move |user, token| {
            // The answer stays the same, so it does not tell who the instance owner is.
            if !sso::can_use_password(&user) {
                return Ok(());
            }

            let url = app_url::to(&format!("/reset-password/{token}?email={}", query_encode(&email)));

            mail::to(&user).queue(ResetPasswordEmail { url, token }).await
        })
        .await?;

    Ok(Redirect::back().with("status", if sso::is_on() { OWNERS_ONLY } else { LINK_SENT }))
}

/// Percent-encodes a query value: each byte that is not a letter, a digit or `-_.~`.
fn query_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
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
            passwordHint => password_rules::for_people(),
        },
    )
}

/// `POST /reset-password`. A wrong token is an error on `email`. The new password logs the user
/// out of each other session, revokes each API token of the user and denies each open device
/// login of the user, because a reset is the path to recover a stolen account. The user logs in
/// on the login page.
pub async fn update(passwords: Passwords<User>, Valid(form): Valid<ResetPassword>) -> laravel::Result<Redirect> {
    password_rules::refuse_common(&form.password, &form.email).await?;

    // A link can be older than single sign-on. It gets the answer of a wrong token.
    let owner_of_link = passwords.validate(&form.email, &form.token).await?;
    if owner_of_link.is_some_and(|user| !sso::can_use_password(&user)) {
        invalid!(email => WRONG_TOKEN);
    }

    let user = passwords.reset(&form.email, &form.token, &form.password).await?;
    api_tokens::revoke_all_of_user(user.id).await?;
    device_authorizations::deny_all_of_user(user.id).await?;
    session::unlock_email(&user.email).await?;

    Ok(Redirect::to("/login").with("status", RESET_DONE))
}
