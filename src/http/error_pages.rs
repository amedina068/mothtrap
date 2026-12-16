//! The error rendering of the PHP app (`withExceptions` in `bootstrap/app.php`). `src/app.rs`
//! calls [`configure`].
//!
//! - The framework renders the views in `resources/views/errors/` for the HTML error pages.
//! - A refused host gets the 400 page with the variables to set.
//! - Each JSON 404 has one body, so the answer never names a model and a record of another
//!   organization looks like a missing record.

use laravel::errors::Errors;
use laravel::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::UntrustedHost;
use crate::services::local_rate_limit::LocalTooManyAttempts;

/// The body of each JSON 404.
pub const NOT_FOUND_MESSAGE: &str = "We cannot find this page.";

pub fn configure(errors: &mut Errors) {
    errors.render(|error: &UntrustedHost, request, status| {
        if request.wants_json() {
            return None;
        }

        let page = laravel::view::view(
            "errors.400",
            data! {
                status => status.as_u16(),
                message => "Bad Request",
                bad_host => error.host.clone(),
                bad_url => error.url.clone(),
                app_url => laravel::config().app.url.clone(),
            },
        );

        Some((status, page).into_response())
    });

    errors.respond(|response, _error, _request| one_not_found_body(response));
    errors.respond(|mut response, error, _request| {
        if let Some(limited) = error.downcast_ref::<LocalTooManyAttempts>() {
            for (name, value) in &limited.headers() {
                if !response.headers().contains_key(name) {
                    response.headers_mut().insert(name.clone(), value.clone());
                }
            }
        }
        response
    });
}

/// Replaces the body of a JSON 404 with [`NOT_FOUND_MESSAGE`]. The other headers stay.
fn one_not_found_body(response: Response) -> Response {
    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"));

    if response.status() != StatusCode::NOT_FOUND || !is_json {
        return response;
    }

    let mut replacement = Json(json!({ "message": NOT_FOUND_MESSAGE }))
        .into_response()
        .with_status(StatusCode::NOT_FOUND);

    for (name, value) in response.headers() {
        if name != CONTENT_TYPE && name != CONTENT_LENGTH {
            replacement.headers_mut().append(name.clone(), value.clone());
        }
    }

    replacement
}
