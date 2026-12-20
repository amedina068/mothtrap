//! `POST /api/v1/auth/token`: the client CLI polls with its device code (RFC 8628 section 3.4).
//! The route needs no token. The first poll after the approval answers the token value one time.
//! Each other answer is 400 with an RFC 8628 error code: `authorization_pending`, `slow_down`,
//! `access_denied`, `expired_token`, or the RFC 6749 codes `invalid_grant`, `invalid_request` and
//! `unsupported_grant_type`.

use laravel::prelude::*;
use serde_json::json;

use super::device_authorizations::{no_store, oauth_error};
use super::json_with_status;
use crate::actions::device_authorizations::{self, INTERVAL, Poll};
use crate::services::api_tokens;
use crate::support::utc;

/// The grant type of RFC 8628. A client can leave it out.
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// The body of a poll. A form body and a JSON body both work.
#[laravel::input]
pub struct TokenRequest {
    pub device_code: Option<String>,
    pub grant_type: Option<String>,
}

pub async fn store(request: Request) -> laravel::Result<Response> {
    let input = request.parse::<TokenRequest>().ok();
    let Some(TokenRequest {
        device_code,
        grant_type,
    }) = input
    else {
        return Ok(oauth_error("invalid_request", "Send device_code as text."));
    };

    if grant_type.as_deref().is_some_and(|grant_type| grant_type != GRANT_TYPE) {
        return Ok(oauth_error(
            "unsupported_grant_type",
            &format!("Send grant_type {GRANT_TYPE}, or leave it out."),
        ));
    }

    let Some(device_code) = device_code else {
        return Ok(oauth_error("invalid_request", "Send device_code as text."));
    };

    Ok(match device_authorizations::poll(&device_code).await? {
        Poll::Pending => oauth_error(
            "authorization_pending",
            "The user did not approve the login yet. Poll again after the interval.",
        ),
        Poll::SlowDown => oauth_error(
            "slow_down",
            &format!("Poll at most one time each {INTERVAL} seconds. Add 5 seconds to the interval."),
        ),
        Poll::Denied => oauth_error("access_denied", "The user denied the login."),
        Poll::Expired => oauth_error("expired_token", "The device code expired. Start a new login."),
        Poll::InvalidGrant => oauth_error(
            "invalid_grant",
            "The device code is not valid, or a poll already got its token. Start a new login.",
        ),
        Poll::Issued(created) => issued(&created),
    })
}

/// The token value one time, and the public fields of the token.
fn issued(created: &api_tokens::NewToken) -> Response {
    let token = &created.token;
    let now = laravel::now().timestamp();
    let mut body = json!({
        "access_token": created.plain_text,
        "token_type": "Bearer",
        "token": {
            "id": token.id,
            "name": token.name,
            "abilities": api_tokens::parse_abilities(token.abilities.as_deref()).unwrap_or_default(),
            "expires_at": utc::iso_opt(token.expires_at),
        },
    });

    if let Some(expires_at) = token.expires_at {
        body["expires_in"] = json!((expires_at.as_second() - now.as_second()).max(0));
    }

    no_store(json_with_status(StatusCode::OK, body))
}
