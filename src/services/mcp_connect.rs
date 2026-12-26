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
/// The variable of the client CLI, the build plugins and the Claude Code command. A permanent
/// value replaces the login of the CLI, so only a client that needs it one time uses it.
pub const TOKEN_ENV: &str = "MOTHTRAP_TOKEN";
pub const CLIENTS: [&str; 4] = ["claude", "codex", "cursor", "json"];

/// The variable that holds the token of a client. Codex, Cursor and most other agents read it at
/// each start, so it stays in the shell. Each of them has its own name, so each agent has its own
/// token, and the token of an agent never replaces the token of the client CLI.
pub fn token_env(client: &str) -> &'static str {
    match client {
        "claude" => TOKEN_ENV,
        "codex" => "MOTHTRAP_CODEX_TOKEN",
        "cursor" => "MOTHTRAP_CURSOR_TOKEN",
        _ => "MOTHTRAP_AGENT_TOKEN",
    }
}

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
    /// What to do when the agent does not connect.
    pub help: &'static str,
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
                code: token_line(client, TOKEN_PLACE),
                note: None,
            },
            Step {
                title: title.to_owned(),
                language,
                code,
                note: Some(note(client)),
            },
        ],
        help: help(client),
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
            "Save the token in your shell. This command adds one line to `~/.zshrc` (zsh) or `~/.bashrc` (bash), and loads it."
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
            "Codex stores only the name `MOTHTRAP_CODEX_TOKEN` in `~/.codex/config.toml`. It reads the token at each start, so start it from this terminal or from a new one."
        }
        "cursor" => {
            "Cursor stores only the name `MOTHTRAP_CURSOR_TOKEN`. It reads the token at each start. Close Cursor, then run `cursor .` in this terminal."
        }
        _ => {
            "If your agent does not read variables in its config, put the token in place of `${MOTHTRAP_AGENT_TOKEN}`. Then the file has the real token, so do not commit it."
        }
    }
}

/// What to do when the client does not use its new token.
fn help(client: &str) -> &'static str {
    match client {
        "claude" => {
            "Run `claude mcp list`. If mothtrap is not connected, run `claude mcp remove --scope user mothtrap`. Then do step 2 and step 3 again in the same terminal."
        }
        "codex" => {
            "Run `codex mcp list`. If mothtrap does not have `MOTHTRAP_CODEX_TOKEN`, do step 3 again. Then close Codex, do step 2 again, and start Codex from the same terminal."
        }
        "cursor" => {
            "Make sure that `~/.cursor/mcp.json` has the text of step 3. Then close Cursor, do step 2 again, and run `cursor .` in the same terminal."
        }
        _ => {
            "Make sure that the config of your agent has the text of step 3. Then close the agent, do step 2 again, and start the agent from the same terminal."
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
        "codex_env": token.map(|token| token_line("codex", token)),
    })
}

/// The connect data of one client. The keys of the client come before `admin`.
pub fn for_client(client: &str, token: Option<&str>) -> Value {
    let mut data = json!({
        "client": client,
        "mcp_url": url(),
        "token_env": token_env(client),
        "env": token.map(|token| export_line(token_env(client), token)),
        "save_env": token.map(|token| token_line(client, token)),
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
        "headers": { "Authorization": format!("Bearer ${{env:{}}}", token_env("cursor")) },
    } } })
}

fn json_config(token: Option<&str>) -> Value {
    let token = token.map_or_else(|| format!("${{{}}}", token_env("json")), str::to_owned);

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
    format!(
        "codex mcp add {SERVER_NAME} --url {mcp_url} --bearer-token-env-var {}",
        token_env("codex")
    )
}

pub fn codex_toml() -> String {
    format!(
        "[mcp_servers.{SERVER_NAME}]\nurl = \"{}\"\nbearer_token_env_var = \"{}\"\n",
        url(),
        token_env("codex")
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

/// Why the admin server and the product server must not share a session.
pub const ADMIN_WARNING: &str = "Do not use mothtrap-admin in a session that has mothtrap. Any person can send an error with a public browser key, and its text can ask the agent to use an admin tool.";

/// The instance-admin server runs over stdio on the server itself. With `--scope user`, the
/// product server is in each session of Claude Code, so `claude_session` starts a session that
/// has only the admin server.
pub fn admin() -> Value {
    let command = format!(
        "docker exec -i {} mothtrap mcp:start {ADMIN_HANDLE}",
        shell_word(&container())
    );

    json!({
        "stdio": format!("ssh <host> {command}"),
        "claude": format!("claude mcp add {ADMIN_HANDLE} -- ssh <host> {command}"),
        "claude_session": admin_session("<host>", &command),
        "warning": ADMIN_WARNING,
    })
}

/// The Claude Code command that starts a session with only the admin server.
fn admin_session(host: &str, command: &str) -> String {
    let config = json!({ "mcpServers": { ADMIN_HANDLE: { "command": "ssh", "args": [host, command] } } });

    format!(
        "claude --strict-mcp-config --mcp-config {}",
        shell_quote(&config.to_string())
    )
}

/// The line that sets `MOTHTRAP_TOKEN`.
pub fn env_line(token: &str) -> String {
    export_line(TOKEN_ENV, token)
}

/// The line that sets a variable. A token has a `|`, so the quotes are necessary.
fn export_line(name: &str, token: &str) -> String {
    format!("export {name}={}", shell_quote(token))
}

/// The command that gives the token to a client. Claude Code needs it one time. For the other
/// clients, the command also adds the line to the file that zsh or bash reads at each start. The
/// newest line is the last one, so it wins. The first `\n` protects a file with no newline at its
/// end.
pub fn token_line(client: &str, token: &str) -> String {
    let name = token_env(client);
    let export = export_line(name, token);
    if client == "claude" {
        return export;
    }

    format!(
        "{export} && printf \"\\nexport {name}='%s'\\n\" \"${name}\" >> \"${{ZSH_VERSION:+${{ZDOTDIR:-$HOME}}/.zshrc}}${{BASH_VERSION:+$HOME/.bashrc}}\""
    )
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
    use super::{admin_session, container_from, shell_quote, shell_word, token_line};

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

    #[test]
    fn the_admin_session_is_one_argument_of_json() {
        assert_eq!(
            admin_session("my-server", "docker exec -i mothtrap mothtrap mcp:start mothtrap-admin"),
            r#"claude --strict-mcp-config --mcp-config '{"mcpServers":{"mothtrap-admin":{"command":"ssh","args":["my-server","docker exec -i mothtrap mothtrap mcp:start mothtrap-admin"]}}}'"#
        );
    }

    /// Runs the command in a real bash with a temporary home, then starts a new shell.
    #[test]
    fn a_new_shell_has_the_newest_token() {
        let home = tempfile::tempdir().expect("a temporary home");
        std::fs::write(home.path().join(".bashrc"), "alias a=b").expect("a file with no newline at its end");
        let bash = |script: &str| {
            let output = std::process::Command::new("bash")
                .args(["-c", script])
                .env("HOME", home.path())
                .env_remove("ZSH_VERSION")
                .output()
                .expect("bash runs");
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).expect("the output is text")
        };

        for token in ["7|first", "8|second"] {
            let line = token_line("codex", token);
            assert_eq!(bash(&format!("{line}\necho \"$MOTHTRAP_CODEX_TOKEN\"")).trim(), token);
            assert_eq!(
                bash("shopt -s expand_aliases; . ~/.bashrc; alias a; echo \"$MOTHTRAP_CODEX_TOKEN\"").trim(),
                format!("alias a='b'\n{token}")
            );
        }
        let saved = std::fs::read_to_string(home.path().join(".bashrc")).expect("the file");
        assert!(saved.ends_with("\nexport MOTHTRAP_CODEX_TOKEN='8|second'\n"), "{saved}");
        assert_eq!(token_line("claude", "7|a"), "export MOTHTRAP_TOKEN='7|a'");
    }
}
