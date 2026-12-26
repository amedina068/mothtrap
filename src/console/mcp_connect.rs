//! `mcp:connect`: the command or the config that connects an MCP client to `/mcp`.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::console::envelope::{EXIT_BAD_INPUT, Output};
use crate::console::tokens::user_or_owner;
use crate::http::handlers::settings::agents;
use crate::services::api_tokens::{self, AGENT};
use crate::services::mcp_connect::{self as connect, CLIENTS, TOKEN_PLACE};
use crate::support::json_text::pretty;

/// Print the command or config that connects an MCP client to this instance.
#[command("mcp:connect")]
pub async fn mcp_connect(
    /// claude, codex, cursor or json.
    #[arg(long, default_value = "claude")]
    client: String,
    /// Give "new" to create a token and put it in the output. The token can read the errors and
    /// change the issues. It cannot delete an issue, change a project or write a release.
    #[arg(long)]
    token: Option<String>,
    /// The email of the user for --token=new. The default is the first owner.
    #[arg(long)]
    user: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "mcp:connect", json);
    let client = client.to_lowercase();

    if !CLIENTS.contains(&client.as_str()) {
        return output.fail(
            EXIT_BAD_INPUT,
            "invalid_client",
            &format!("The client \"{client}\" is not known."),
            "Use --client=claude, codex, cursor or json.",
        );
    }

    let mut created = None;

    if let Some(option) = &token {
        if option != "new" {
            return output.fail(
                EXIT_BAD_INPUT,
                "invalid_token_option",
                "The --token option takes only the value \"new\".",
                "Run the command again with --token=new, or without --token.",
            );
        }

        let Some(owner) = user_or_owner(user.as_deref()).await? else {
            return output.fail(
                EXIT_BAD_INPUT,
                "user_not_found",
                "No user matches for the new token.",
                "Run mothtrap install first, or give --user=<email>.",
            );
        };
        let abilities: Vec<String> = AGENT.iter().map(|ability| (*ability).to_owned()).collect();
        let new = api_tokens::create_token(&owner, &format!("mcp-{client}"), &abilities, None)
            .await?
            .map_err(|error| laravel::Error::msg(error.0))?;
        let mut described = serde_json::to_value(api_tokens::describe_with(&new.token, Some(&owner)))?;
        described["value"] = json!(new.plain_text);
        created = Some((new.plain_text, described));
    }

    let mut data = connect::for_client(&client, created.as_ref().map(|(plain, _)| plain.as_str()));
    data["token"] = created.map_or(Value::Null, |(_, described)| described);

    if !output.wants_json() {
        render(&mut output, &data)?;
    }

    output.ok(&data)
}

fn render(output: &mut Output<'_>, data: &Value) -> laravel::Result<()> {
    let client = data["client"].as_str().unwrap_or_default();

    if data["token"].is_null() {
        output.line(format!(
            "# Set the token first. To make one, open {}{}, or run docker exec {} mothtrap mcp:connect --client={client} --token=new.",
            laravel::config().app.url.trim_end_matches('/'),
            agents::PAGE,
            connect::container()
        ));
        output.line(connect::token_line(client, TOKEN_PLACE));
    } else if let Some(line) = data["save_env"].as_str() {
        output.line(line);
    }

    if let Some(command) = data["command"].as_str() {
        output.line(command);
    }

    if let Some(toml) = data["config_toml"].as_str() {
        output.line("");
        output.line("# Or add this to ~/.codex/config.toml:");
        output.line(toml.trim_end());
    }

    if !data["config"].is_null() {
        if let Some(path) = data["path"].as_str() {
            output.line(format!("# {path}"));
        }

        output.line(pretty(&data["config"])?);
    }

    if let Some(note) = data["note"].as_str() {
        output.line("");
        output.line(format!("# {}", note.replace('`', "")));
    }

    output.line("");
    output.line(format!("# {}", connect::ADMIN_WARNING));
    output.line("# This command starts a Claude Code session with only the instance-admin server:");
    output.line(data["admin"]["claude_session"].as_str().unwrap_or_default());

    Ok(())
}
