//! The commands and the config that connect an MCP client to `/mcp`. This is the one source of
//! them: the page "AI agents (MCP)", `mcp:connect`, `install --with-token`, `/llms.txt` and
//! `/skill.md` use it, and a test compares README.md and INSTALL.md with it.
//!
//! One connection opens each project of the user, so each command writes the config of the user,
//! not the config of one folder.

use serde::Serialize;
use serde_json::{Value, json};

use crate::mcp::ADMIN_HANDLE;

pub const SERVER_NAME: &str = "mothtrap";
pub const TOKEN_ENV: &str = "MOTHTRAP_TOKEN";
pub const CLIENTS: [&str; 4] = ["claude", "codex", "cursor", "json"];

/// The place of the token in a command that has no token yet. The page puts the new token there.
pub const TOKEN_PLACE: &str = "<token>";

/// The first prompt for a new connection. It needs each project, so it also shows that one
/// connection is enough.
pub const FIRST_PROMPT: &str = "List my Mothtrap projects. Then show me the newest unresolved error of each project.";

/// One step of a client: a text with code between backticks, and what to copy.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub title: String,
    pub language: &'static str,
    pub code: String,
    /// What the client does with the token, or what to do when the step fails.
    pub note: Option<&'static str>,
}

/// The steps of one client for the page. The token is not in them.
#[derive(Debug, Clone, Serialize)]
pub struct Guide {
    pub id: &'static str,
    /// The label of the choice, and the name of the new token.
    pub name: &'static str,
    pub steps: [Step; 2],
}

/// The steps of each client, in the order of `CLIENTS`.
pub fn guides() -> Vec<Guide> {
    CLIENTS.iter().map(|client| guide(client)).collect()
}

fn guide(client: &'static str) -> Guide {
    let (title, language, code) = match client {
        "claude" => (
            "Add Mothtrap to Claude Code. Run this one time, in any folder.",
            "bash",
            claude(),
        ),
        "codex" => (
            "Add Mothtrap to Codex. Run this one time, in any folder.",
            "bash",
            codex(),
        ),
        "cursor" => (
            "Add this to `~/.cursor/mcp.json`. If the file has other servers, add only the `mothtrap` part.",
            "json",
            pretty_or_compact(&cursor_config()),
        ),
        _ => (
            "Add this to the MCP config of your user, not to the config of one folder.",
            "json",
            pretty_or_compact(&json_config(None)),
        ),
    };

    Guide {
        id: client,
        name: client_name(client),
        steps: [
            Step {
                title: variable_title(client).to_owned(),
                language: "bash",
                code: env_line(TOKEN_PLACE),
                note: None,
            },
            Step {
                title: title.to_owned(),
                language,
                code,
                note: Some(note(client)),
            },
        ],
    }
}

/// The name of a client, for the choices of the page and for the token that the page makes.
pub fn client_name(client: &str) -> &'static str {
    match client {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "cursor" => "Cursor",
        _ => "Other agent",
    }
}

/// Claude Code needs the variable one time. The other clients read it at each start.
fn variable_title(client: &str) -> &'static str {
    match client {
        "claude" => "Set the token in your terminal.",
        _ => {
            "Add this line to `~/.zshrc` (zsh) or `~/.bashrc` (bash), so the token stays after you close the terminal. Then open a new terminal."
        }
    }
}

/// Where the client keeps the token, and how to correct a connection that fails.
pub fn note(client: &str) -> &'static str {
    match client {
        "claude" => {
            "Claude Code stores the real token in `~/.claude.json`, so you can close the terminal after this step. If Claude Code says that mothtrap already exists, run `claude mcp remove --scope user mothtrap` first."
        }
        "codex" => {
            "Codex stores only the name `MOTHTRAP_TOKEN` in `~/.codex/config.toml`. It reads the token at each start, so start it from a terminal that has the variable."
        }
        "cursor" => {
            "Cursor stores only the name `MOTHTRAP_TOKEN`. It reads the token at each start. Close Cursor, then run `cursor .` in the new terminal."
        }
        _ => {
            "If your agent does not read variables in its config, put the token in place of `${MOTHTRAP_TOKEN}`. Then the file has the real token, so do not commit it."
        }
    }
}

fn pretty_or_compact(config: &Value) -> String {
    crate::support::json_text::pretty(config).unwrap_or_else(|_| config.to_string())
}

/// The upgrade note for the MCP configs of v0.2.0. The image has no `php` command, so a config
/// that starts the admin server with PHP stops working. The text output of `status`
/// and `doctor` shows it. The commands do not look for old configs.
pub const V020_CONFIG_NOTE: &str = "Note: an MCP config of v0.2.0 that starts the admin server with PHP stops working. Change its command to mothtrap mcp:start mothtrap-admin. Run mothtrap mcp:connect to print the new config.";

/// The URL of `/mcp` on `APP_URL`.
pub fn url() -> String {
    format!("{}/mcp", laravel::config().app.url.trim_end_matches('/'))
}

/// The `connect` object of `install --with-token`.
pub fn summary(token: Option<&str>) -> Value {
    json!({
        "mcp_url": url(),
        "token_env": TOKEN_ENV,
        "env": token.map(env_line),
        "claude": claude(),
        "codex": codex(),
    })
}

/// The connect data of one client. The keys of the client come before `admin`.
pub fn for_client(client: &str, token: Option<&str>) -> Value {
    let mut data = json!({
        "client": client,
        "mcp_url": url(),
        "token_env": TOKEN_ENV,
        "env": token.map(env_line),
        "note": note(client),
    });
    let extra = match client {
        "claude" => json!({ "command": claude() }),
        "codex" => json!({ "command": codex(), "config_toml": codex_toml() }),
        "cursor" => json!({
            "path": "~/.cursor/mcp.json",
            "config": cursor_config(),
        }),
        _ => json!({ "config": json_config(token) }),
    };

    if let (Value::Object(data), Value::Object(extra)) = (&mut data, extra) {
        data.extend(extra);
        data.insert("admin".into(), admin());
    }

    data
}

fn cursor_config() -> Value {
    json!({ "mcpServers": { SERVER_NAME: {
        "url": url(),
        "headers": { "Authorization": format!("Bearer ${{env:{TOKEN_ENV}}}") },
    } } })
}

fn json_config(token: Option<&str>) -> Value {
    let token = token.map_or_else(|| format!("${{{TOKEN_ENV}}}"), str::to_owned);

    json!({ "mcpServers": { SERVER_NAME: {
        "type": "http",
        "url": url(),
        "headers": { "Authorization": format!("Bearer {token}") },
    } } })
}

pub fn claude() -> String {
    claude_line(&url())
}

/// The Claude Code line for an MCP URL. The default scope of `claude mcp add` is one folder, so
/// the line needs `--scope user`.
pub fn claude_line(mcp_url: &str) -> String {
    format!(
        "claude mcp add --scope user --transport http {SERVER_NAME} {mcp_url} --header \"Authorization: Bearer ${{{TOKEN_ENV}}}\""
    )
}

pub fn codex() -> String {
    codex_line(&url())
}

/// The Codex line for an MCP URL. `codex mcp add` always writes the config of the user.
pub fn codex_line(mcp_url: &str) -> String {
    format!("codex mcp add {SERVER_NAME} --url {mcp_url} --bearer-token-env-var {TOKEN_ENV}")
}

pub fn codex_toml() -> String {
    format!(
        "[mcp_servers.{SERVER_NAME}]\nurl = \"{}\"\nbearer_token_env_var = \"{TOKEN_ENV}\"\n",
        url()
    )
}

/// The container name when `MOTHTRAP_CONTAINER` is not set, as in `install.sh`.
pub const DEFAULT_CONTAINER: &str = "mothtrap";

/// The name of the container of this app (`MOTHTRAP_CONTAINER`), for the `docker exec`
/// commands that the app prints.
pub fn container() -> String {
    container_from(
        laravel::config()
            .section::<crate::config::mothtrap::Mothtrap>()
            .container
            .clone(),
    )
}

fn container_from(value: Option<String>) -> String {
    value
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_CONTAINER.to_owned())
}

/// The instance-admin server runs over stdio on the server itself.
pub fn admin() -> Value {
    let command = format!(
        "docker exec -i {} mothtrap mcp:start {ADMIN_HANDLE}",
        shell_word(&container())
    );

    json!({
        "stdio": format!("ssh <host> {command}"),
        "claude": format!("claude mcp add {ADMIN_HANDLE} -- ssh <host> {command}"),
    })
}

/// The line that sets the token. A token has a `|`, so the quotes are necessary.
pub fn env_line(token: &str) -> String {
    format!("export {TOKEN_ENV}={}", shell_quote(token))
}

/// A container name as one shell word. A Docker name has only `[a-zA-Z0-9_.-]`, so it needs
/// quotes only when the variable holds something else.
fn shell_word(text: &str) -> String {
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if plain { text.to_owned() } else { shell_quote(text) }
}

/// The text in single quotes for a POSIX shell, as `escapeshellarg` in PHP.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::{container_from, shell_quote, shell_word};

    #[test]
    fn the_container_name_comes_from_the_variable() {
        assert_eq!(container_from(Some("mothtrap-dogfood".into())), "mothtrap-dogfood");
        assert_eq!(container_from(Some("  ".into())), "mothtrap");
        assert_eq!(container_from(None), "mothtrap");
        assert_eq!(shell_word("mothtrap-dogfood"), "mothtrap-dogfood");
        assert_eq!(shell_word("a b"), "'a b'");
    }

    #[test]
    fn a_value_is_quoted_for_the_shell() {
        assert_eq!(shell_quote("1|abc"), "'1|abc'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
