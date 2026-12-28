use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::services::password_confirmation::{self, Waiting};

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

        return Ok((StatusCode::LOCKED, body).into_response());
    }

    Ok(Redirect::to(Waiting::of(&request).url()).into_response())
}
