use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;

/// The session key of the last password confirmation, in Unix seconds. The confirm-password page
/// writes it. The PHP app used the same key.
pub const PASSWORD_CONFIRMED_AT: &str = "auth.password_confirmed_at";

/// A confirmation stays valid for 3 hours, as `AUTH_PASSWORD_TIMEOUT` in the PHP app (rule C1).
pub const PASSWORD_TIMEOUT_SECONDS: i64 = 10_800;

/// The session key that `Redirect::intended` reads after the confirmation.
const INTENDED: &str = "url.intended";

const CONFIRM_PASSWORD: &str = "/user/confirm-password";

/// Sends the user to the confirm-password page unless the password was confirmed in the last 3
/// hours, as the `password.confirm` middleware of the PHP app (rule C2).
///
/// After the confirmation, the user returns to the intended URL: the URL of a `GET`, or the page
/// that sent a form. A form URL itself cannot take a `GET`.
#[middleware]
pub async fn require_password_confirmation(request: Request, next: Next) -> laravel::Result<Response> {
    let session = request.session()?.clone();
    let now = laravel::now().timestamp().as_second();
    let confirmed = session
        .get::<i64>(PASSWORD_CONFIRMED_AT)
        .is_some_and(|confirmed_at| now - confirmed_at < PASSWORD_TIMEOUT_SECONDS);

    if confirmed {
        return Ok(next.run(request).await);
    }

    let intended = if request.method() == Method::GET {
        request.full_url()
    } else {
        previous_url(&request)
    };

    session.put(INTENDED, intended);

    Ok(Redirect::to(CONFIRM_PASSWORD).into_response())
}

/// The page that sent the request, from the `Referer`. Only a URL of this app counts, so the
/// header cannot send the user to another site after the confirmation.
fn previous_url(request: &Request) -> String {
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let referer = request.header("referer").unwrap_or_default();

    if referer.starts_with('/') && !referer.starts_with("//") {
        format!("{app_url}{referer}")
    } else if referer == app_url || referer.starts_with(&format!("{app_url}/")) {
        referer.to_owned()
    } else {
        format!("{app_url}/")
    }
}
