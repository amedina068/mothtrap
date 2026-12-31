//! The error rendering of the PHP app (`withExceptions` in `bootstrap/app.php`). `src/app.rs`
//! calls [`configure`].
//!
//! - The framework renders the views in `resources/views/errors/` for the HTML error pages.
//! - The 404 page of a missing issue also links to the issues of its project.
//! - A refused host gets the 400 page, or a JSON answer, with the variables to set.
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
            let body = json!({ "message": unknown_host_help(&error.host, &error.url) });

            return Some((status, Json(body)).into_response());
        }

        let page = view(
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
    errors.respond(|response, _error, request| missing_issue_page(response, request.path()));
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

/// The help of the 400 page for an API client. Any client can read it, so it does not name `APP_URL`
/// of this instance.
fn unknown_host_help(host: &str, url: &str) -> String {
    format!(
        "This instance does not answer at {host}. For a domain name with HTTPS, set APP_DOMAIN. For this \
         address, set APP_URL={url}. To also accept this address and keep the current URL, set \
         TRUSTED_HOSTS={host}. Then start the container again."
    )
}

/// Adds a link to the issue list on the 404 page of `/projects/{project}/issues/{issue}`. The link
/// comes from the path only, so the page does not tell whether the project exists.
fn missing_issue_page(response: Response, path: &str) -> Response {
    let is_html = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));

    let Some(project) = project_of_issue_path(path) else {
        return response;
    };

    if response.status() != StatusCode::NOT_FOUND || !is_html {
        return response;
    }

    let page = view(
        "errors.404",
        data! {
            status => StatusCode::NOT_FOUND.as_u16(),
            message => "Not Found",
            issues_url => format!("/projects/{project}/issues"),
        },
    );

    with_other_headers((StatusCode::NOT_FOUND, page).into_response(), &response)
}

/// The project of `/projects/{project}/issues/{issue}`, with only digits as the ids.
fn project_of_issue_path(path: &str) -> Option<u64> {
    let (project, issue) = path.strip_prefix("/projects/")?.split_once("/issues/")?;

    issue.parse::<u64>().ok()?;
    project.parse().ok()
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

    let replacement = Json(json!({ "message": NOT_FOUND_MESSAGE }))
        .into_response()
        .with_status(StatusCode::NOT_FOUND);

    with_other_headers(replacement, &response)
}

/// Copies the headers of the first response, but not those of its body.
fn with_other_headers(mut replacement: Response, first: &Response) -> Response {
    for (name, value) in first.headers() {
        if name != CONTENT_TYPE && name != CONTENT_LENGTH {
            replacement.headers_mut().append(name.clone(), value.clone());
        }
    }

    replacement
}
