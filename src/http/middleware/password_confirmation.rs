use laravel::http::{IntoResponse, Next, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::services::password_confirmation;

/// Asks for the password again when the last confirmation is older than the timeout, as
/// `RequirePassword` in Laravel PHP. A browser goes to `/user/confirm-password` and comes back to
/// this URL after the confirmation. A JSON request gets `423`.
#[middleware]
pub async fn require_password(request: Request, next: Next) -> laravel::Result<Response> {
    let session = request.session()?;

    if password_confirmation::is_recent(session) {
        return Ok(next.run(request).await);
    }

    if request.expects_json() {
        let body = Json(json!({ "message": "Password confirmation required." }));

        return Ok((laravel::http::StatusCode::LOCKED, body).into_response());
    }

    password_confirmation::remember_intended(session, &request);

    Ok(Redirect::to("/user/confirm-password").into_response())
}
