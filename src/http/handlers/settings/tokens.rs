//! The token page: the API tokens of the signed-in user for the REST API, the MCP server and the
//! client CLI. Each route needs a recent password confirmation.
//!
//! A user sees and revokes only the tokens of the user. A token of another user answers 404. The
//! page makes product tokens only, never an `instance_admin` token. The value of a new token
//! shows one time, in the `api_token` flash. The list never holds a value or a hash.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::toast_success;
use crate::models::{PersonalAccessToken, User};
use crate::services::api_tokens::{self, InvalidTokenRequest, NewToken};
use crate::services::project_urls;
use crate::support::utc;

/// The URL of the page. Each action goes back to it.
pub const PAGE: &str = "/settings/tokens";

/// The expiry choices of the form, in the format of `api_tokens::parse_expiry`.
pub const EXPIRIES: [&str; 6] = ["7d", "30d", "90d", "180d", "365d", "never"];

/// The expiry of a new token when the form gives none.
pub const DEFAULT_EXPIRY: &str = "90d";

#[laravel::input]
#[validate(authenticated)]
pub struct StoreToken {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, max_items(6))]
    pub abilities: Vec<String>,
    #[validate(one_of(["7d", "30d", "90d", "180d", "365d", "never"]))]
    pub expiry: Option<String>,
}

/// The `{token}` of the route. A value that is not a number answers 404.
#[derive(Deserialize)]
pub struct TokenParam {
    token: i64,
}

/// The fields of a token that the page shows. Never the value or the hash.
#[derive(Debug, Serialize)]
struct TokenRow {
    id: i64,
    name: String,
    abilities: Vec<String>,
    created_at: Option<String>,
    last_used_at: Option<String>,
    expires_at: Option<String>,
    expired: bool,
}

impl TokenRow {
    fn new(token: PersonalAccessToken, now: Timestamp) -> Self {
        Self {
            abilities: api_tokens::parse_abilities(token.abilities.as_deref()).unwrap_or_default(),
            created_at: utc::iso_opt(token.created_at),
            last_used_at: utc::iso_opt(token.last_used_at),
            expires_at: utc::iso_opt(token.expires_at),
            expired: token.expires_at.is_some_and(|expires_at| expires_at <= now),
            id: token.id,
            name: token.name,
        }
    }
}

/// `GET /settings/tokens`.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let now = laravel::now().timestamp();
    let tokens: Vec<TokenRow> = api_tokens::of_user(user.id)
        .await?
        .into_iter()
        .map(|token| TokenRow::new(token, now))
        .collect();

    Ok(inertia::render(
        "settings/Tokens",
        props! {
            tokens,
            abilities => api_tokens::PRODUCT,
            expiries => EXPIRIES,
            defaultExpiry => DEFAULT_EXPIRY,
            mothtrapUrl => project_urls::mothtrap(),
        },
    ))
}

/// `POST /settings/tokens`: creates a product token and flashes its value one time.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreToken>,
) -> laravel::Result<Redirect> {
    if let Err(InvalidTokenRequest(message)) = api_tokens::check_product_abilities(&form.abilities) {
        invalid!(abilities => message);
    }

    let expiry = form.expiry.as_deref().unwrap_or(DEFAULT_EXPIRY);
    let created = match api_tokens::parse_expiry(Some(expiry)) {
        Ok(expires_at) => api_tokens::create_token(&user, &form.name, &form.abilities, expires_at).await?,
        Err(error) => Err(error),
    };
    let created = match created {
        Ok(created) => created,
        Err(InvalidTokenRequest(message)) => invalid!(abilities => message),
    };

    tracing::info!(
        user_id = user.id.get(),
        token_id = created.token.id,
        "The user created an API token on the token page."
    );
    flash_new(&created)?;

    Ok(Redirect::to(PAGE))
}

/// Shows the value of a new token one time.
pub fn flash_new(created: &NewToken) -> laravel::Result<()> {
    inertia::flash(
        "api_token",
        json!({ "id": created.token.id, "name": created.token.name, "value": created.plain_text }),
    )
}

/// `DELETE /settings/tokens/{token}`: revokes one token of the user.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(TokenParam { token }): Params<TokenParam>,
) -> laravel::Result<Redirect> {
    let token = api_tokens::find_of_user(user.id, token)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let token_id = token.id;

    token.delete().await?;
    tracing::info!(
        user_id = user.id.get(),
        token_id,
        "The user revoked an API token on the token page."
    );
    toast_success("Token revoked.")?;

    Ok(Redirect::to(PAGE))
}
