//! The page "AI agents (MCP)": the steps that connect Claude Code, Codex, Cursor or another agent
//! to the MCP server, and a token for the agent. Each route needs a recent password confirmation.
//!
//! The new token has the abilities of `mcp:connect --token=new`. Its value shows one time, in the
//! `api_token` flash, as on the token page.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::tokens::{DEFAULT_EXPIRY, flash_new};
use crate::models::User;
use crate::services::api_tokens::{self, AGENT};
use crate::services::mcp_connect;
use crate::support::utc;

pub const PAGE: &str = "/settings/agents";

#[laravel::input]
#[validate(authenticated)]
pub struct StoreAgentToken {
    #[validate(required, one_of(["claude", "codex", "cursor", "json"]))]
    pub client: String,
}

/// A token for an agent. Never the value or the hash.
#[derive(Debug, Serialize)]
struct AgentRow {
    id: i64,
    name: String,
    last_used_at: Option<String>,
}

/// `GET /settings/agents`.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let now = laravel::now().timestamp();
    let agents: Vec<AgentRow> = api_tokens::of_user(user.id)
        .await?
        .into_iter()
        .filter(|token| token.expires_at.is_none_or(|expires_at| expires_at > now))
        .filter(|token| api_tokens::parse_abilities(token.abilities.as_deref()).is_some_and(|list| list == AGENT))
        .map(|token| AgentRow {
            last_used_at: utc::iso_opt(token.last_used_at),
            id: token.id,
            name: token.name,
        })
        .collect();

    Ok(inertia::render(
        "settings/Agents",
        props! {
            clients => mcp_connect::guides(),
            firstPrompt => mcp_connect::FIRST_PROMPT,
            tokenPlace => mcp_connect::TOKEN_PLACE,
            expiry => DEFAULT_EXPIRY,
            agents,
        },
    ))
}

/// `POST /settings/agents`: creates a token for an agent and flashes its value one time.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreAgentToken>,
) -> laravel::Result<Redirect> {
    let abilities: Vec<String> = AGENT.iter().map(|ability| (*ability).to_owned()).collect();
    let expires_at = api_tokens::parse_expiry(Some(DEFAULT_EXPIRY)).map_err(|error| laravel::Error::msg(error.0))?;
    let created = api_tokens::create_token(&user, mcp_connect::client_name(&form.client), &abilities, expires_at)
        .await?
        .map_err(|error| laravel::Error::msg(error.0))?;

    tracing::info!(
        user_id = user.id.get(),
        token_id = created.token.id,
        "The user created an API token for an agent."
    );
    flash_new(&created)?;

    Ok(Redirect::to(PAGE))
}
