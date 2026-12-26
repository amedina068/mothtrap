//! Checks for the docs that name two binaries with the name `mothtrap`: the server binary in the
//! container and the client CLI on the computer of the user.

#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use std::collections::BTreeSet;

use app::services::agent_docs::{
    CLIENT_FEATURES_SERVER, CLIENT_HEADING, CLIENT_INSTALL_POWERSHELL, CLIENT_INSTALL_SHELL, CLIENT_MIN_SERVER,
    CLIENT_REPOSITORY, COMMANDS, SERVER_HEADING, TOKEN_ENV,
};
use app::services::mcp_connect::{CLIENTS, token_env};

/// The texts of the time before a release of the client CLI: the first release, and v0.2.0 with
/// the device login. No doc has them now.
pub const NO_RELEASE_TEXTS: [&str; 6] = [
    "first release is coming",
    "build it from source",
    "has no release yet",
    "in development",
    "next release of the client cli",
    "until that release",
];

/// The text from the line `heading` to the next heading of the same level or higher.
pub fn part<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.split(' ').next().unwrap_or_default().len();
    let start = text
        .match_indices(&format!("{heading}\n"))
        .map(|(at, _)| at)
        .find(|at| *at == 0 || text[..*at].ends_with('\n'))
        .unwrap_or_else(|| panic!("the part {heading} exists"))
        + heading.len();
    let rest = &text[start..];
    let end = (1..=level)
        .filter_map(|count| rest.find(&format!("\n{} ", "#".repeat(count))))
        .min()
        .unwrap_or(rest.len());

    &rest[..end]
}

/// The client part and the server part of a doc. `extra` makes the headings one level lower,
/// for example `#` for `### Client CLI (on your computer)`.
pub fn both_parts<'a>(text: &'a str, extra: &str) -> (&'a str, &'a str) {
    (
        part(text, &format!("{extra}{CLIENT_HEADING}")),
        part(text, &format!("{extra}{SERVER_HEADING}")),
    )
}

/// Each env name that starts with `MOTHTRAP_` and holds `TOKEN`.
pub fn token_env_names(text: &str) -> BTreeSet<String> {
    text.match_indices("MOTHTRAP_")
        .map(|(at, _)| {
            text[at..]
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect::<String>()
        })
        .filter(|name| name.contains("TOKEN"))
        .collect()
}

/// Asserts that each token env name of `text` is `MOTHTRAP_TOKEN` or the variable of an agent.
pub fn assert_one_token_env(text: &str, doc: &str) {
    let names = token_env_names(text);
    assert!(
        names
            .iter()
            .all(|name| name == TOKEN_ENV || CLIENTS.iter().any(|client| name == token_env(client))),
        "{doc} has other token env names: {names:?}"
    );
}

/// Each `mothtrap <server command>` in `text` with no `docker exec` before it. A name with a colon
/// is a server command. `doctor` is a command of both binaries, so it does not count.
pub fn bare_server_commands(text: &str) -> Vec<String> {
    let plain: Vec<&str> = COMMANDS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !name.contains(':') && *name != "doctor")
        .collect();

    text.match_indices("mothtrap ")
        .filter_map(|(at, word)| {
            let name: String = text[at + word.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_'))
                .collect();
            let server = name.contains(':') || plain.contains(&name.as_str());
            let before = &text[..at];
            let wrapped = [
                "docker exec mothtrap ",
                "docker exec -i mothtrap ",
                "docker compose exec -T web ",
            ]
            .iter()
            .any(|prefix| before.ends_with(prefix));

            (server && !wrapped).then(|| format!("mothtrap {name}"))
        })
        .collect()
}

/// Asserts that `text` has none of the texts of the time before the first release of the client
/// CLI.
pub fn assert_released(text: &str, doc: &str) {
    let lower = text.to_lowercase();
    for stale in NO_RELEASE_TEXTS {
        assert!(!lower.contains(stale), "{doc} still says: {stale}");
    }
}

/// The offset of the first command line `mothtrap auth login --url <url>` with no `--with-token`:
/// the device login.
fn device_login_line(client: &str) -> Option<usize> {
    let mut offset = 0;
    for line in client.split_inclusive('\n') {
        let command = line.trim_start();
        if command.starts_with("mothtrap auth login --url ") && !command.contains("--with-token") {
            return Some(offset);
        }
        offset += line.len();
    }

    None
}

/// Asserts that the client part shows the two install lines of the CLI README, the repository and
/// the server versions. Then it asserts the order: the install, then the device login with
/// `auth login --url`, then the login with `--with-token`, then `skills install`.
pub fn assert_client_install(client: &str, doc: &str) {
    assert!(client.contains(CLIENT_REPOSITORY), "{doc}");
    assert!(
        client.contains(&format!("The client CLI needs Mothtrap {CLIENT_MIN_SERVER} or later.")),
        "{doc}"
    );
    assert!(
        client.contains(&format!(
            "The device login, the project slugs and short ids in paths, and `issues assign --to <email>` need Mothtrap {CLIENT_FEATURES_SERVER} or later."
        )),
        "{doc}"
    );
    assert!(client.contains(CLIENT_INSTALL_POWERSHELL), "{doc}");
    assert!(
        client.contains("add `--device`") || client.contains("add --device"),
        "{doc}"
    );
    assert_released(client, doc);

    let position = |needle: &str| client.find(needle).unwrap_or_else(|| panic!("{doc} has no {needle}"));
    let install = position(CLIENT_INSTALL_SHELL);
    let device = device_login_line(client).unwrap_or_else(|| panic!("{doc} has no device login line"));
    let token = position("| mothtrap auth login --url ");
    let skills = position("mothtrap skills install\n");
    assert!(install < device, "{doc}: install before the device login");
    assert!(device < token, "{doc}: the device login before --with-token");
    assert!(token < skills, "{doc}: auth login before skills install");
}
