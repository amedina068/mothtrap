use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;

use crate::services::instance_setup;

/// Sends the entry pages of a new instance to the setup page. It reads the database only for
/// `GET /` and `GET /login`. Every other request passes with no query.
#[middleware]
pub async fn redirect_to_setup(request: Request, next: Next) -> laravel::Result<Response> {
    let entry_page = request.method() == Method::GET && matches!(request.path(), "/" | "/login");

    if entry_page && instance_setup::is_needed().await? {
        return Ok(Redirect::to("/setup").into_response());
    }

    Ok(next.run(request).await)
}
