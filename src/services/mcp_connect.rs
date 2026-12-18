//! The commands and the config that connect an MCP client to `/mcp`, as `McpConnect` in the PHP
//! app. `mcp:connect` and `install --with-token` print them.

use serde_json::{Value, json};

use crate::mcp::ADMIN_HANDLE;

pub const SERVER_NAME: &str = "rustybar";
pub const TOKEN_ENV: &str = "MOTHTRAP_TOKEN";
pub const CLIENTS: [&str; 4] = ["claude", "codex", "cursor", "json"];

/// The upgrade note for the MCP configs of v0.2.0. The image has no `php` command, so a config
/// that starts the admin server with PHP stops working. The text output of `status`
/// and `doctor` shows it. The commands do not look for old configs.
pub const V020_CONFIG_NOTE: &str = "Note: an MCP config of v0.2.0 that starts the admin server with PHP stops working. Change its command to rustybar mcp:start rustybar-admin. Run rustybar mcp:connect to print the new config.";

/// The URL of `/mcp` on `APP_URL`.
pub fn url() -> String {
    format!("{}/mcp", laravel::config().app.url.trim_end_matches('/'))
}

/// The `connect` object of `install --with-token`.
pub fn summary(token: Option<&str>) -> Value {
    json!({
        "mcp_url": url(),
        "token_env": TOKEN_ENV,
        "env": env_line(token),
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
        "env": env_line(token),
    });
    let extra = match client {
        "claude" => json!({ "command": claude() }),
        "codex" => json!({ "command": codex(), "config_toml": codex_toml() }),
        "cursor" => json!({
            "path": "~/.cursor/mcp.json",
            "config": { "mcpServers": { SERVER_NAME: {
                "url": url(),
                "headers": { "Authorization": format!("Bearer ${{env:{TOKEN_ENV}}}") },
            } } },
        }),
        _ => json!({
            "config": { "mcpServers": { SERVER_NAME: {
                "type": "http",
                "url": url(),
                "headers": { "Authorization": format!("Bearer {}", token.map_or_else(|| format!("${{{TOKEN_ENV}}}"), str::to_owned)) },
            } } },
        }),
    };

    if let (Value::Object(data), Value::Object(extra)) = (&mut data, extra) {
        data.extend(extra);
        data.insert("admin".into(), admin());
    }

    data
}

pub fn claude() -> String {
    format!(
        "claude mcp add --transport http {SERVER_NAME} {} --header \"Authorization: Bearer ${{{TOKEN_ENV}}}\"",
        url()
    )
}

pub fn codex() -> String {
    format!(
        "codex mcp add {SERVER_NAME} --url {} --bearer-token-env-var {TOKEN_ENV}",
        url()
    )
}

pub fn codex_toml() -> String {
    format!(
        "[mcp_servers.{SERVER_NAME}]\nurl = \"{}\"\nbearer_token_env_var = \"{TOKEN_ENV}\"\n",
        url()
    )
}

/// The container name when `MOTHTRAP_CONTAINER` is not set, as in `install.sh`.
pub const DEFAULT_CONTAINER: &str = "rustybar";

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
        "docker exec -i {} rustybar mcp:start {ADMIN_HANDLE}",
        shell_word(&container())
    );

    json!({
        "stdio": format!("ssh <host> {command}"),
        "claude": format!("claude mcp add {ADMIN_HANDLE} -- ssh <host> {command}"),
    })
}

fn env_line(token: Option<&str>) -> Option<String> {
    token.map(|token| format!("export {TOKEN_ENV}={}", shell_quote(token)))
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
        assert_eq!(container_from(Some("rustybar-dogfood".into())), "rustybar-dogfood");
        assert_eq!(container_from(Some("  ".into())), "rustybar");
        assert_eq!(container_from(None), "rustybar");
        assert_eq!(shell_word("rustybar-dogfood"), "rustybar-dogfood");
        assert_eq!(shell_word("a b"), "'a b'");
    }

    #[test]
    fn a_value_is_quoted_for_the_shell() {
        assert_eq!(shell_quote("1|abc"), "'1|abc'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
