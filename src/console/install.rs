//! `install`: prepares the instance and creates the owner, the first organization and the
//! first project. A second run creates nothing and returns `exists`.
//!
//! The Docker entrypoint runs `install --prepare --no-interaction`. The PHP app made the
//! `public/storage` link there. The Rust app serves no uploaded files, so `prepared.storage_link`
//! is `not_needed`.

use std::io::IsTerminal as _;

use laravel::console::{Console, command};
use laravel::hash::Password;
use serde_json::{Map, Value, json};

use crate::actions::create_instance_owner::{self, NewOwner};
use crate::actions::project_keys;
use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_CONFLICT, EXIT_OK, ErrorItem, Output};
use crate::console::projects::text;
use crate::mcp::args::{Args, Rule};
use crate::models::{KeyValue, Organization, Project, User};
use crate::services::api_tokens::{self, PRODUCT};
use crate::services::two_factor::random_alphanumeric;
use crate::services::{login_link, mcp_connect, projects};

const NAME: &str = "install";

/// Prepare this instance and create the owner, the organization and the first project.
#[command("install")]
pub async fn install(
    /// The name of the owner.
    #[arg(long)]
    name: Option<String>,
    /// The email of the owner.
    #[arg(long)]
    email: Option<String>,
    /// The name of the first organization.
    #[arg(long)]
    organization: Option<String>,
    /// The name of the first project.
    #[arg(long)]
    project: Option<String>,
    /// Prepare the instance only, and create no account.
    #[arg(long)]
    prepare: bool,
    /// Also create an API token with this name for the owner, and return the MCP connect
    /// commands.
    #[arg(long)]
    with_token: Option<String>,
    /// Also give the first project a Sentry key and two Rollbar tokens. These keys are deprecated.
    /// v1.0.0 removes them.
    #[arg(long)]
    legacy_keys: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let prepared = json!({ "storage_link": "not_needed" });

    if prepare {
        return Output::new(console, NAME, json).ok(&json!({ "status": "prepared", "prepared": prepared }));
    }

    if with_token.as_deref().is_some_and(|name| name.trim().is_empty()) {
        return Output::new(console, NAME, json).fail(
            EXIT_BAD_INPUT,
            "invalid_token_name",
            "The --with-token option needs a name.",
            "Run the command again with --with-token=agent.",
        );
    }

    let first_owner = User::query()
        .filter(User::is_owner.eq(true))
        .order_by(User::id.asc())
        .first()
        .await?;

    if let Some(owner) = first_owner {
        let mut output = Output::new(console, NAME, json);
        output.note(format!(
            "An owner already exists ({}). No account was created.",
            owner.email
        ));

        return finish(&mut output, &owner, "exists", prepared, with_token.as_deref(), None).await;
    }

    if User::query().exists().await? {
        return Output::new(console, NAME, json).fail(
            EXIT_CONFLICT,
            "users_without_owner",
            "This instance has users, but no owner. The install command creates only the first user.",
            "Make an existing user the owner in the database: set users.is_owner to true.",
        );
    }

    let interactive = !json && std::io::stdin().is_terminal();
    let name = match name.filter(|name| !name.is_empty()) {
        Some(name) => Some(name),
        None if interactive => Some(console.ask("Name").required(true).await?),
        None => None,
    };
    let email = match email.filter(|email| !email.is_empty()) {
        Some(email) => Some(email),
        None if interactive => Some(console.ask("Email").required(true).await?),
        None => None,
    };
    let mut output = Output::new(console, NAME, json);

    let (Some(name), Some(email)) = (name, email) else {
        return output.fail(
            EXIT_BAD_INPUT,
            "missing_option",
            "Give --name and --email to create the owner.",
            "Run mothtrap install --name=\"Your Name\" --email=you@example.com --json.",
        );
    };

    let messages = check_owner(&name, &email, organization.as_deref(), project.as_deref()).await?;

    if !messages.is_empty() {
        if !output.wants_json() {
            for message in &messages {
                output.console.error(message);
            }
        }

        let errors: Vec<ErrorItem> = messages
            .iter()
            .map(|message| {
                ErrorItem::new(
                    "invalid_input",
                    message,
                    "Correct the option and run the command again.",
                )
            })
            .collect();

        return output.respond(EXIT_BAD_INPUT, &json!({ "status": "invalid" }), &errors);
    }

    // Nobody sees the random password. The owner logs in with the one-time login URL, and can set
    // a password in the settings.
    let first = Box::pin(create_instance_owner::create_first_owner(NewOwner {
        name,
        email,
        password: Password::from(random_alphanumeric(40)?),
        organization,
        project,
    }))
    .await?
    .ok_or_else(|| laravel::Error::msg("another process created the first user"))?;
    let owner = first.user;

    output.note(format!("Created the owner {}.", owner.email));
    output.warn("Back up the app key now (/data/.secrets/app_key in the Docker image). The key encrypts the notification settings.");

    finish(
        &mut output,
        &owner,
        "created",
        prepared,
        with_token.as_deref(),
        Some(NewInstance {
            server_key: &first.server_key.value,
            legacy_keys,
        }),
    )
    .await
}

/// The Laravel rules of a new owner: the name, a unique email, the organization and the project.
/// Each field that fails gives one message.
async fn check_owner(
    name: &str,
    email: &str,
    organization: Option<&str>,
    project: Option<&str>,
) -> laravel::Result<Vec<String>> {
    let mut values = Map::new();
    values.insert("name".into(), json!(name));
    values.insert("email".into(), json!(email));
    values.insert("organization".into(), json!(organization.unwrap_or_default()));
    values.insert("project".into(), json!(project.unwrap_or_default()));

    let rules: [(&str, &[Rule]); 4] = [
        ("name", &[Rule::Required, Rule::Str, Rule::Max(255)]),
        ("email", &[Rule::Required, Rule::Str, Rule::Email, Rule::Max(255)]),
        ("organization", &[Rule::Str, Rule::Max(255)]),
        ("project", &[Rule::Str, Rule::Max(255)]),
    ];
    let args = Args::new(&values);
    let mut messages: Vec<String> = rules
        .iter()
        .filter_map(|rule| args.validate(std::slice::from_ref(rule)).err())
        .collect();

    if User::query().filter(User::email.eq(email)).exists().await? {
        messages.push("The email has already been taken.".to_owned());
    }

    Ok(messages)
}

/// The values of a run that created the owner: the server key of the first project, which shows
/// one time, and the `--legacy-keys` option.
struct NewInstance<'a> {
    server_key: &'a KeyValue,
    legacy_keys: bool,
}

/// Writes the result of a run that has an owner. Each run with `--with-token` makes a new token.
async fn finish(
    output: &mut Output<'_>,
    owner: &User,
    status: &str,
    prepared: Value,
    with_token: Option<&str>,
    created: Option<NewInstance<'_>>,
) -> laravel::Result<u8> {
    let organization_ids = projects::organization_ids(owner.id).await?;
    let organization = Organization::query()
        .filter(Organization::id.is_in(organization_ids))
        .order_by(Organization::id.asc())
        .first()
        .await?;
    let project = match &organization {
        Some(organization) => {
            Project::query()
                .filter(Project::organization_id.eq(organization.id) & Project::is_live())
                .order_by(Project::id.asc())
                .first()
                .await?
        }
        None => None,
    };
    if let (Some(created), Some(project)) = (&created, &project)
        && created.legacy_keys
    {
        project_keys::create_legacy_keys(project.id).await?;
    }

    let project = match &project {
        Some(project) => {
            let mut connection = projects::connection(project, None).await?;

            // A new install shows the full server key one time. A second run has only its hint.
            if let Some(created) = &created {
                projects::with_server_key(&mut connection, created.server_key);
            }

            connection
        }
        None => Value::Null,
    };

    let mut data = json!({
        "status": status,
        "owner": { "id": owner.id, "name": owner.name, "email": owner.email },
        "organization": organization.map(|organization| json!({
            "id": organization.id,
            "name": organization.name,
            "slug": organization.slug,
        })),
        "project": project,
        "app_url": laravel::config().app.url,
        "login_url": login_link::create(owner).await?,
        "login_url_expires_in_minutes": login_link::MINUTES,
        "next_steps": {
            "mothtrap": "Set MOTHTRAP_URL to project.mothtrap.url and MOTHTRAP_KEY to project.mothtrap.server_key in the back end. The server key shows only when the command creates it. To get a new one, rotate it on the Keys page. Use project.mothtrap.browser_key in the front end.",
            "rustybar": "Set MOTHTRAP_URL to project.mothtrap.url and MOTHTRAP_KEY to project.mothtrap.server_key in the back end. The server key shows only when the command creates it. To get a new one, rotate it on the Keys page. Use project.mothtrap.browser_key in the front end.",
            "sentry": "Set the DSN of the Sentry SDK to project.dsn.",
            "rollbar": "Set the access token of the Rollbar SDK to project.rollbar.access_token. For rollbar-php, rollbar-laravel and pyrollbar, set the endpoint to project.rollbar.endpoint. For rollbar.js, set the endpoint to project.rollbar.item_url.",
        },
        "prepared": prepared,
    });

    if let Some(token_name) = with_token {
        let abilities: Vec<String> = PRODUCT.iter().map(|ability| (*ability).to_owned()).collect();
        let token = api_tokens::create_token(owner, token_name, &abilities, None)
            .await?
            .map_err(|error| laravel::Error::msg(error.0))?;
        let mut described = serde_json::to_value(api_tokens::describe_with(&token.token, Some(owner)))?;
        described["value"] = json!(token.plain_text);
        data["token"] = described;
        data["connect"] = mcp_connect::summary(Some(&token.plain_text));
    }

    if !output.wants_json() {
        print_result(output, &data);
    }

    output.respond(EXIT_OK, &data, &[])
}

fn print_result(output: &mut Output<'_>, data: &Value) {
    output.line("");
    output.line(format!(
        "  Log in one time with this link. It expires in {} minutes:",
        login_link::MINUTES
    ));
    output.line(format!("  {}", text(&data["login_url"])));

    let project = &data["project"];

    if project.is_object() {
        output.line("");
        output.line(format!(
            "  Send the errors of \"{}\" with a Mothtrap SDK. Use these values:",
            text(&project["name"])
        ));
        output.line(format!("  MOTHTRAP_URL: {}", text(&project["mothtrap"]["url"])));
        if project["mothtrap"]["server_key"].is_string() {
            output.line(format!(
                "  Server key (MOTHTRAP_KEY, keep it secret, it shows only now): {}",
                text(&project["mothtrap"]["server_key"])
            ));
        } else {
            output.line(format!(
                "  Server key: {}. Rotate it on the Keys page to see a new value.",
                text(&project["mothtrap"]["server_key_hint"])
            ));
        }
        output.line(format!(
            "  Browser key (for the front end): {}",
            text(&project["mothtrap"]["browser_key"])
        ));
    }

    if project["dsn"].is_string() {
        output.line("");
        output.line("  The Sentry and Rollbar SDKs are deprecated. Until v1.0.0, a Sentry SDK can use this DSN:");
        output.line(format!("  {}", text(&project["dsn"])));
    }

    if project["rollbar"]["access_token"].is_string() {
        output.line("");
        output.line("  A Rollbar SDK can use this access token:");
        output.line(format!("  {}", text(&project["rollbar"]["access_token"])));
        output.line("  The endpoint for rollbar-php, rollbar-laravel and pyrollbar:");
        output.line(format!("  {}", text(&project["rollbar"]["endpoint"])));
        output.line("  The endpoint for rollbar.js:");
        output.line(format!("  {}", text(&project["rollbar"]["item_url"])));
    }

    if data["token"].is_object() {
        output.line("");
        output.line(format!(
            "  API token \"{}\": {}",
            text(&data["token"]["name"]),
            text(&data["token"]["value"])
        ));
        output.line("  Keep this token now. The command does not show it again.");
        output.line("");
        output.line("  Connect Claude Code. Export the token, then add the server:");
        output.line(format!("  {}", text(&data["connect"]["env"])));
        output.line(format!("  {}", text(&data["connect"]["claude"])));
    }

    output.line("");
}
