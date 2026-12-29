//! The approval page of the device login: `/device`. The client CLI shows a user code and this
//! URL. The signed-in user enters or confirms the code, checks the client name and the abilities,
//! and approves or denies. Each route needs a verified email and a recent password confirmation,
//! as the token page.
//!
//! The page never holds the device code or a token value: the CLI gets the token from the token
//! route. A wrong user code counts in a limit of each user (`CODE_FAILURES`).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::actions::device_authorizations::{self, BAD_CODE};
use crate::http::handlers::settings::tokens::{DEFAULT_EXPIRY, EXPIRIES};
use crate::models::{DeviceAuthorization, User};
use crate::services::api_tokens::{self, InvalidTokenRequest};
use crate::services::local_rate_limit::LocalRateLimits;
use crate::support::utc;

/// The URL of the page. Each action goes back to it.
pub const PAGE: &str = "/device";

/// The longest code text that the page reads.
const MAX_CODE_LENGTH: usize = 32;

#[laravel::query]
pub struct DeviceQuery {
    /// The user code, from the form or from `verification_uri_complete`.
    pub code: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ApproveDevice {
    #[validate(required, max_length(32))]
    pub user_code: String,
    #[validate(one_of(["7d", "30d", "90d", "180d", "365d", "never"]))]
    pub expiry: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DenyDevice {
    #[validate(required, max_length(32))]
    pub user_code: String,
}

/// The fields of a pending login that the page shows. Never the device code or the row id.
#[derive(Debug, Serialize)]
struct LoginRow {
    user_code: String,
    client_name: String,
    abilities: Vec<String>,
    expires_at: String,
}

impl LoginRow {
    fn new(authorization: &DeviceAuthorization) -> Self {
        Self {
            user_code: device_authorizations::display_user_code(&authorization.user_code),
            client_name: authorization.client_name.clone(),
            abilities: authorization.ability_list(),
            expires_at: utc::iso(authorization.expires_at),
        }
    }
}

/// `GET /device`: the code form, or the pending login of the code in `?code=`.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    limits: Inject<LocalRateLimits>,
    Query(query): Query<DeviceQuery>,
) -> laravel::Result<Page> {
    let entered: Option<String> = query
        .code
        .map(|code| code.trim().chars().take(MAX_CODE_LENGTH).collect())
        .filter(|code: &String| !code.is_empty());
    let (authorization, error) = match entered.as_deref() {
        Some(input) => match device_authorizations::find_pending(&limits, user.id, input).await? {
            Ok(authorization) => (Some(LoginRow::new(&authorization)), None),
            Err(refusal) => (None, Some(refusal.message())),
        },
        None => (None, None),
    };
    let code = entered.map(|input| {
        device_authorizations::normalize_user_code(&input)
            .map_or(input, |code| device_authorizations::display_user_code(&code))
    });

    Ok(inertia::render(
        "settings/Device",
        props! {
            code,
            authorization,
            error,
            expiries => EXPIRIES,
            defaultExpiry => DEFAULT_EXPIRY,
        },
    ))
}

/// `PUT /device`: approves the login. The next poll of the CLI creates the token for this user.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    limits: Inject<LocalRateLimits>,
    Valid(form): Valid<ApproveDevice>,
) -> laravel::Result<Redirect> {
    let authorization = pending(&limits, &user, &form.user_code).await?;
    let expiry = form.expiry.as_deref().unwrap_or(DEFAULT_EXPIRY);
    let expires_at = match api_tokens::parse_expiry(Some(expiry)) {
        Ok(expires_at) => expires_at,
        Err(InvalidTokenRequest(message)) => invalid!(expiry => message),
    };

    if !device_authorizations::approve(&authorization, &user, expires_at).await? {
        invalid!(user_code => BAD_CODE);
    }

    inertia::flash(
        "device_login",
        json!({ "result": "approved", "client_name": authorization.client_name }),
    )?;

    Ok(Redirect::to(PAGE))
}

/// `DELETE /device`: denies the login. The CLI gets `access_denied`.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    limits: Inject<LocalRateLimits>,
    Valid(form): Valid<DenyDevice>,
) -> laravel::Result<Redirect> {
    let authorization = pending(&limits, &user, &form.user_code).await?;

    if !device_authorizations::deny(&authorization, &user).await? {
        invalid!(user_code => BAD_CODE);
    }

    inertia::flash(
        "device_login",
        json!({ "result": "denied", "client_name": authorization.client_name }),
    )?;

    Ok(Redirect::to(PAGE))
}

/// The pending login of the code, or a validation error on `user_code`.
async fn pending(limits: &LocalRateLimits, user: &User, user_code: &str) -> laravel::Result<DeviceAuthorization> {
    match device_authorizations::find_pending(limits, user.id, user_code).await? {
        Ok(authorization) => Ok(authorization),
        Err(refusal) => invalid!(user_code => refusal.message()),
    }
}
