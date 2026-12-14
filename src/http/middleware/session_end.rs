use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;

pub const SESSION_ENDED: &str = "Your session ended. Log in again.";

/// Runs before `Authenticate`. When a guest sends an Inertia visit or a form, the login page shows
/// why the user has to log in again. A plain `GET` by a guest gets no notice, and a JSON request
/// gets the `401` of `Authenticate`.
#[middleware]
pub async fn flash_session_end(request: Request, next: Next) -> laravel::Result<Response> {
    let visit = request.header("x-inertia").is_some() || request.method() != Method::GET;

    if visit && !request.expects_json() && !request.authenticated().await? {
        request.session()?.flash("status", SESSION_ENDED);
    }

    Ok(next.run(request).await)
}
