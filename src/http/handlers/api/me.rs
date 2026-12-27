//! `GET /api/v1/me`: the user of the token, the organizations of the user with the roles, the
//! token, and the versions of the server. A client calls it to check a token.

use laravel::prelude::*;
use serde_json::json;

use super::data;
use crate::ingest::http::batch::PROTOCOL_VERSION;
use crate::services::api_tokens::{ApiToken, PRODUCT};
use crate::services::{current_organization, instance_status};
use crate::support::utc;

/// The token shows its id, name, abilities and times. Never its secret or its hash. `abilities`
/// lists the product abilities that the token can use, so a token with no list shows all of them.
pub async fn show(token: ApiToken) -> laravel::Result<Response> {
    let organizations: Vec<_> = current_organization::memberships(&token.user)
        .await?
        .into_iter()
        .map(|membership| {
            json!({
                "id": membership.organization.id,
                "name": membership.organization.name,
                "slug": membership.organization.slug,
                "role": membership.role.as_str(),
            })
        })
        .collect();
    let abilities: Vec<&str> = PRODUCT.into_iter().filter(|ability| token.allows(ability)).collect();

    data(json!({
        "user": {
            "id": token.user.id,
            "name": token.user.name,
            "email": token.user.email,
        },
        "organizations": organizations,
        "token": {
            "id": token.token.id,
            "name": token.token.name,
            "abilities": abilities,
            "expires_at": utc::iso_opt(token.token.expires_at),
            "last_used_at": utc::iso_opt(token.token.last_used_at),
        },
        "server": {
            "version": instance_status::version(),
            "protocol": PROTOCOL_VERSION,
        },
    }))
}
