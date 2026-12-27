//! `POST /api/v1/auth/device`: starts a device login of the client CLI (RFC 8628 section 3.1). The
//! route needs no token. Each answer has `Cache-Control: no-store`. An error answers 400 with the
//! RFC 6749 body `{"error", "error_description"}`.

use laravel::http::header::CACHE_CONTROL;
use laravel::prelude::*;
use serde_json::json;

use super::json_with_status;
use crate::actions::device_authorizations::{self, EXPIRES_IN, INTERVAL, StartRefusal};
use crate::services::project_urls;

/// The body of a device request. A form body and a JSON body both work.
#[laravel::input]
pub struct DeviceRequest {
    /// The name of the client, for example `mothtrap-cli on laptop`. The token gets this name.
    pub client_name: Option<String>,
    /// The product abilities of the token. With no list, the token gets each product ability
    /// but `issues:delete`.
    pub abilities: Option<Vec<String>>,
}

/// Starts the login and answers the device code, the user code and the approval URLs.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let Ok(input) = request.parse::<DeviceRequest>() else {
        return Ok(oauth_error(
            "invalid_request",
            "Send client_name as text and abilities as a list of text.",
        ));
    };

    let started = match device_authorizations::start(input.client_name.as_deref(), input.abilities.as_deref()).await? {
        Ok(started) => started,
        Err(StartRefusal::InvalidRequest(message)) => return Ok(oauth_error("invalid_request", &message)),
        Err(StartRefusal::InvalidScope(message)) => return Ok(oauth_error("invalid_scope", &message)),
    };
    let user_code = device_authorizations::display_user_code(&started.authorization.user_code);
    let verification_uri = format!("{}/device", project_urls::mothtrap());

    Ok(no_store(json_with_status(
        StatusCode::OK,
        json!({
            "device_code": started.device_code,
            "user_code": user_code,
            "verification_uri_complete": format!("{verification_uri}?code={user_code}"),
            "verification_uri": verification_uri,
            "expires_in": EXPIRES_IN,
            "interval": INTERVAL,
        }),
    )))
}

/// A 400 answer with an RFC 6749 error code, for example `invalid_request`.
pub fn oauth_error(code: &str, description: &str) -> Response {
    no_store(json_with_status(
        StatusCode::BAD_REQUEST,
        json!({ "error": code, "error_description": description }),
    ))
}

/// Adds `Cache-Control: no-store`, as RFC 6749 asks for each answer with a credential.
pub fn no_store(response: Response) -> Response {
    response.with_header(CACHE_CONTROL, "no-store")
}
