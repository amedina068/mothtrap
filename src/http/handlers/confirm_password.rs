//! The password confirmation page. Pages that need a recent confirmation send the user here
//! (`require_password`), and the user comes back after the right password.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde_json::json;

use crate::http::toast_info;
use crate::models::User;
use crate::services::password_confirmation::{self, Waiting};
use crate::services::sso;

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    pub password: Option<Password>,
    /// The page to open after the confirmation.
    #[serde(default, rename = "return")]
    pub return_to: Option<String>,
    /// `1` when an action waits.
    #[serde(default)]
    pub interrupted: Option<String>,
}

#[laravel::query]
pub struct WaitingQuery {
    #[serde(rename = "return")]
    pub return_to: Option<String>,
    pub interrupted: Option<String>,
}

/// `GET /user/confirm-password`. `interrupted` tells that the person must click a button again. With
/// single sign-on, the identity provider confirms the user, and an instance owner can also use the
/// password.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<WaitingQuery>,
    request: Request,
) -> Page {
    let waiting = Waiting::new(
        query.return_to.as_deref(),
        query.interrupted.as_deref(),
        &request.origin(),
    );

    inertia::render(
        "auth/ConfirmPassword",
        props! {
            returnTo => waiting.return_to,
            interrupted => waiting.interrupted,
            canUsePassword => sso::can_use_password(&user),
            canUseSso => sso::is_on(),
        },
    )
}

/// `POST /user/confirm-password`. A wrong password is an error on `password`. A JSON client gets
/// `201`. A browser goes to the page that waits, or to the dashboard.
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

    let waiting = Waiting::new(
        form.return_to.as_deref(),
        form.interrupted.as_deref(),
        &request.origin(),
    );

    Ok(continue_to(&waiting)?.into_response())
}

/// Opens the page that waited for the confirmation. When an action waited, a message says that it
/// did not run.
pub fn continue_to(waiting: &Waiting) -> laravel::Result<Redirect> {
    if waiting.interrupted {
        toast_info("Nothing changed yet. Do the action again.")?;
    }

    Ok(Redirect::to(waiting.page()))
}

/// `GET /user/confirmed-password-status`: `{confirmed: bool}`.
pub async fn status(_user: Authenticated<User>, session: Session) -> Json<serde_json::Value> {
    Json(json!({ "confirmed": password_confirmation::is_recent(&session) }))
}
