//! The email verification notice, the link in the email and the resend button, as Fortify serves
//! them in the PHP app. Dashboard routes need a verified email (`RequireVerifiedEmail`).

use laravel::auth::{EmailVerification, InvalidVerificationLink, MustVerifyEmail};
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::actions::email_verification;
use crate::models::User;

/// The status that the notice page turns into a message.
pub const LINK_SENT: &str = "verification-link-sent";

/// `GET /email/verify`. A verified user goes to the dashboard.
#[laravel::auth::page(verification_notice)]
pub async fn notice(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Response> {
    if user.has_verified_email() {
        return Ok(Redirect::to("/dashboard").into_response());
    }

    Ok(inertia::render("auth/VerifyEmail", props! { status => session.get::<String>("status") }).into_response())
}

/// `GET /email/verify/{id}/{hash}`: the signed link in the email. A link of another user, a
/// changed link or an expired link answers 403. The user goes to the dashboard with
/// `?verified=1`.
#[laravel::auth::page(verify_email)]
pub async fn verify(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    request
        .validate_signature(&[])
        .map_err(|invalid| laravel::Error::new(403, invalid))?;

    let is_for_user = request.route("id") == Some(user.id.to_string().as_str());
    let hash = request.route("hash").unwrap_or_default();

    if !is_for_user || !email_verification::verify(user.id, hash).await? {
        return Err(laravel::Error::new(403, InvalidVerificationLink));
    }

    Ok(Redirect::to("/dashboard?verified=1"))
}

/// `POST /email/verification-notification`: sends a new link. A verified user goes to the
/// dashboard and gets no mail.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    verification: EmailVerification<User>,
) -> laravel::Result<Redirect> {
    if user.has_verified_email() {
        return Ok(Redirect::to("/dashboard"));
    }

    verification.send_link(&user).await?;

    Ok(Redirect::back().with("status", LINK_SENT))
}
