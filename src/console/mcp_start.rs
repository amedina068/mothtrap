//! The stdio transport of the MCP servers, `rustybar mcp:start <handle>`, as `mcp:start` of `laravel/mcp`:
//! one JSON-RPC message on each line of stdin, and one answer on each line of stdout.
//!
//! - `rustybar-admin` is the instance-admin server. Shell access to the server is the access
//!   control, so it needs no token.
//! - `rustybar` is the product server. It reads the API token from `MOTHTRAP_TOKEN` (or the old
//!   name `RUSTYBAR_TOKEN`), because each product tool acts as a user. The PHP app had no stdio
//!   product server.

use laravel::console::{Console, command};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::config::env_names;
use crate::mcp::protocol::{self, Reply};
use crate::mcp::{ADMIN_HANDLE, Caller, PRODUCT_HANDLE, ServerKind, Transport};
use crate::services::api_tokens;
use crate::services::mcp_connect::TOKEN_ENV;

/// Start an MCP server over stdio.
#[command("mcp:start", long_running)]
pub async fn mcp_start(
    /// The handle of the server: rustybar-admin or rustybar.
    handle: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let (server, caller) = match handle.as_str() {
        ADMIN_HANDLE => (ServerKind::Admin, Caller::stdio()),
        PRODUCT_HANDLE => {
            let token = match env_names::var(TOKEN_ENV) {
                Some(value) => api_tokens::authenticate(value.trim()).await?,
                None => None,
            };
            let Some(token) = token.filter(api_tokens::ApiToken::is_product_token) else {
                console.error(format!("Set {TOKEN_ENV} to an API token with a product ability."));

                return Ok(1);
            };

            (
                ServerKind::Product,
                Caller {
                    token: Some(token),
                    transport: Transport::Stdio,
                },
            )
        }
        _ => {
            console.error(format!("MCP Server with name [{handle}] not found."));

            return Ok(1);
        }
    };

    let shutdown = console.trap_shutdown()?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();

    loop {
        let line = tokio::select! {
            line = lines.next_line() => line?,
            () = shutdown.wait() => None,
        };
        let Some(line) = line else {
            break;
        };

        for message in replies(protocol::handle(server, &caller, line.as_bytes()).await) {
            console.line(message);
        }
    }

    Ok(0)
}

/// The lines of an answer. A notification has none.
pub fn replies(reply: Reply) -> Vec<String> {
    match reply {
        Reply::None => Vec::new(),
        Reply::One(message) => vec![protocol::encode(&message)],
        Reply::Stream(messages) => messages.iter().map(protocol::encode).collect(),
    }
}
