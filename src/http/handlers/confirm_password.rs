//! The password confirmation page. Pages that need a recent confirmation send the user here
//! (`require_password`), and the user comes back after the right password.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde_json::json;

use crate::models::User;
use crate::services::{password_confirmation, sso};

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    pub password: Option<Password>,
}

/// `GET /user/confirm-password`. `interrupted` tells that the person must click a button again. With
/// single sign-on, the identity provider confirms the user, and an instance owner can also use the
/// password.
pub async fn show(Authenticated(user): Authenticated<User>, session: Session) -> Page {
    inertia::render(
        "auth/ConfirmPassword",
        props! {
            interrupted => password_confirmation::interrupted_an_action(&session),
            canUsePassword => sso::can_use_password(&user),
            canUseSso => sso::is_on(),
        },
    )
}

/// `POST /user/confirm-password`. A wrong password is an error on `password`. A JSON client gets
/// `201`. A browser goes to the intended page, or to the dashboard.
pub async fn store(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<ConfirmPassword>,
) -> laravel::Result<Response> {
    let confirmed = match &form.password {
        Some(password) if sso::can_use_password(&user) => auth.check_password(password).await?,
        _ => false,
    };

    if !confirmed {
        // The text of the Fortify `ConfirmablePasswordController`, which the e2e smoke checks.
        invalid!(password => "The provided password was incorrect.");
    }

    let request = form.request();
    let session = request.session()?;
    password_confirmation::confirm(session);

    if request.expects_json() {
        return Ok((StatusCode::CREATED, Json(json!({}))).into_response());
    }

    let target =
        password_confirmation::pull_intended(session, &request.origin()).unwrap_or_else(|| "/dashboard".to_owned());

    Ok(Redirect::to(target).into_response())
}

/// `GET /user/confirmed-password-status`: `{confirmed: bool}`.
pub async fn status(_user: Authenticated<User>, session: Session) -> Json<serde_json::Value> {
    Json(json!({ "confirmed": password_confirmation::is_recent(&session) }))
}
