//! The two-factor management routes of the security page, with the Fortify paths, statuses and
//! JSON shapes of the PHP app. Each route needs a recent password confirmation.
//!
//! The secret key, the QR code and the recovery codes are secrets, so they never go into a page
//! prop. While the setup is pending, the setup dialog reads them from the JSON routes. After the
//! user confirms the setup, the JSON routes answer 404 (B-064). The recovery codes then show one
//! time, in the `recovery_codes` flash after the confirm and after a regenerate.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde_json::{Value, json};

use crate::actions::two_factor;
use crate::models::User;
use crate::services::two_factor as totp;

/// The flash key of the recovery codes.
pub const RECOVERY_CODES_FLASH: &str = "recovery_codes";

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmCode {
    pub code: Option<String>,
}

/// `POST /user/two-factor-authentication`: starts the setup.
pub async fn enable(Authenticated(mut user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    two_factor::enable(&mut user).await?;

    Ok(answer(&request, "two-factor-authentication-enabled"))
}

/// `POST /user/confirmed-two-factor-authentication`: turns two-factor authentication on with a
/// code from the app. The recovery codes show one time in the flash.
pub async fn confirm(
    Authenticated(mut user): Authenticated<User>,
    form: ValidRequest<ConfirmCode>,
) -> laravel::Result<Response> {
    let codes = two_factor::confirm(&mut user, form.code.as_deref()).await?;
    inertia::flash(RECOVERY_CODES_FLASH, codes)?;

    Ok(answer(form.request(), "two-factor-authentication-confirmed"))
}

/// `DELETE /user/two-factor-authentication`.
pub async fn disable(Authenticated(mut user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    two_factor::disable(&mut user).await?;

    Ok(answer(&request, "two-factor-authentication-disabled"))
}

/// `GET /user/two-factor-qr-code`: `{svg, url}` of a pending setup.
pub async fn qr_code(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let secret = pending_secret(&user)?;
    let url = totp::otpauth_url(&laravel::config().app.name, &user.email, &secret);

    Ok(Json(json!({ "svg": totp::qr_svg(&url)?, "url": url })))
}

/// `GET /user/two-factor-secret-key`: `{secretKey}` of a pending setup.
pub async fn secret_key(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "secretKey": pending_secret(&user)? })))
}

/// `GET /user/two-factor-recovery-codes`: the codes of a pending setup.
pub async fn recovery_codes(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<String>>> {
    pending_secret(&user)?;

    Ok(Json(two_factor::recovery_codes(&user)?))
}

/// `POST /user/two-factor-recovery-codes`: replaces the codes. The new codes show one time in the
/// flash.
pub async fn regenerate_recovery_codes(
    Authenticated(mut user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let codes = two_factor::regenerate_recovery_codes(&mut user).await?;
    inertia::flash(RECOVERY_CODES_FLASH, codes)?;

    Ok(answer(&request, "recovery-codes-generated"))
}

/// The answer of a setup write, as the Fortify responses: `200` with an empty JSON string for a
/// client that wants JSON, else a redirect back with the `status` flash.
fn answer(request: &Request, status: &'static str) -> Response {
    if request.wants_json() {
        return Json(json!("")).into_response();
    }

    Redirect::back().with("status", status).into_response()
}

/// The secret of a pending setup. Answers 404 when the user has no setup or confirmed it.
fn pending_secret(user: &User) -> laravel::Result<String> {
    if user.two_factor_confirmed_at.is_some() {
        laravel::abort!(StatusCode::NOT_FOUND);
    }

    two_factor::secret(user)?.or_abort(StatusCode::NOT_FOUND)
}
