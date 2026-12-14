//! `rustybar:token:create`, `rustybar:token:list` and `rustybar:token:revoke`: the API tokens of
//! the REST API and the MCP servers. No command shows a token value again after its creation.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_OK, Output};
use crate::models::{PersonalAccessToken, User};
use crate::services::api_tokens::{self, PRODUCT, USER_TYPE};

/// Create an API token for a user.
#[command("rustybar:token:create")]
pub async fn token_create(
    /// The email of the user. The default is the first owner.
    #[arg(long)]
    user: Option<String>,
    /// The name of the token.
    #[arg(long)]
    name: Option<String>,
    /// A comma-separated list. The default is all of issues:read, issues:write, projects:read,
    /// projects:write, releases:read. Or instance_admin alone.
    #[arg(long)]
    abilities: Option<String>,
    /// never, a duration (30d, 12h, 45m) or a date.
    #[arg(long, default_value = "never")]
    expires: String,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:token:create", json);
    let Some(owner) = user_or_owner(user.as_deref()).await? else {
        return match user {
            Some(email) => output.fail(
                EXIT_BAD_INPUT,
                "user_not_found",
                &format!("No user has the email {email}."),
                "Run php artisan rustybar:user:list to find the email.",
            ),
            None => output.fail(
                EXIT_BAD_INPUT,
                "no_owner",
                "This instance has no owner.",
                "Run php artisan rustybar:install first, or give --user=<email>.",
            ),
        };
    };

    let name = name.unwrap_or_default();

    if name.trim().is_empty() {
        return output.fail(
            EXIT_BAD_INPUT,
            "missing_option",
            "Give the token a name with --name.",
            "Run the command again with --name=agent.",
        );
    }

    let abilities: Vec<String> = match &abilities {
        None => PRODUCT.iter().map(|ability| (*ability).to_owned()).collect(),
        Some(list) => list.split(',').map(str::to_owned).collect(),
    };
    let created = match api_tokens::parse_expiry(Some(&expires)) {
        Ok(expires_at) => api_tokens::create_token(&owner, &name, &abilities, expires_at).await?,
        Err(error) => Err(error),
    };
    let created = match created {
        Ok(created) => created,
        Err(error) => {
            return output.fail(
                EXIT_BAD_INPUT,
                "invalid_token_request",
                &error.0,
                "Correct the option and run the command again.",
            );
        }
    };

    if !output.wants_json() {
        output.note(format!("Created the token \"{name}\" for {}.", owner.email));
        output.line(format!("  Token: {}", created.plain_text));
        output.warn("Keep this token now. The command does not show it again.");
    }

    let mut token = serde_json::to_value(api_tokens::describe_with(&created.token, Some(&owner)))?;
    token["value"] = json!(created.plain_text);

    output.ok(&json!({ "token": token }))
}

/// List the API tokens. The values are never shown.
#[command("rustybar:token:list")]
pub async fn token_list(
    /// Show only the tokens of the user with this email.
    #[arg(long)]
    user: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:token:list", json);
    let tokens = match user.as_deref().filter(|email| !email.is_empty()) {
        Some(email) => {
            let Some(owner) = User::query().filter(User::email.eq(email)).first().await? else {
                return output.fail(
                    EXIT_BAD_INPUT,
                    "user_not_found",
                    &format!("No user has the email {email}."),
                    "Run php artisan rustybar:user:list to find the email.",
                );
            };

            describe_tokens(Some(owner.id)).await?
        }
        None => describe_tokens(None).await?,
    };

    if output.wants_json() {
        return output.ok(&json!({ "tokens": tokens }));
    }

    if tokens.is_empty() {
        output.note("No token matches.");

        return Ok(EXIT_OK);
    }

    let text = |value: &Value| value.as_str().unwrap_or("never").to_owned();
    let rows: Vec<[String; 6]> = tokens
        .iter()
        .map(|token| {
            [
                token["id"].to_string(),
                token["name"].as_str().unwrap_or_default().to_owned(),
                token["user"]["email"].as_str().unwrap_or_default().to_owned(),
                token["abilities"]
                    .as_array()
                    .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                    .unwrap_or_default(),
                text(&token["last_used_at"]),
                text(&token["expires_at"]),
            ]
        })
        .collect();

    output
        .console
        .table(["ID", "Name", "User", "Abilities", "Last used", "Expires"], rows);

    Ok(EXIT_OK)
}

/// The fields of each token, oldest first. `user_id` limits the list to the tokens of one user.
pub async fn describe_tokens(user_id: Option<i64>) -> laravel::Result<Vec<Value>> {
    let mut query = PersonalAccessToken::query();

    if let Some(user_id) = user_id {
        query = query
            .filter(PersonalAccessToken::tokenable_type.eq(USER_TYPE) & PersonalAccessToken::tokenable_id.eq(user_id));
    }

    let tokens = query.order_by(PersonalAccessToken::id.asc()).get().await?;
    let mut list = Vec::with_capacity(tokens.len());

    for token in &tokens {
        list.push(serde_json::to_value(api_tokens::describe(token).await?)?);
    }

    Ok(list)
}

/// Revoke one API token.
#[command("rustybar:token:revoke")]
pub async fn token_revoke(
    /// The id of the token, from rustybar:token:list.
    id: String,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:token:revoke", json);
    let parsed = id
        .parse::<i64>()
        .ok()
        .filter(|_| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()));

    let Some(token_id) = parsed else {
        return output.fail(
            EXIT_BAD_INPUT,
            "invalid_id",
            &format!("The token id \"{id}\" is not a number."),
            "Run php artisan rustybar:token:list to find the id.",
        );
    };

    if !api_tokens::revoke(token_id).await? {
        return output.fail(
            EXIT_BAD_INPUT,
            "token_not_found",
            &format!("No token has the id {id}. Nothing changed."),
            "Run php artisan rustybar:token:list to find the id.",
        );
    }

    output.note(format!("Revoked the token {id}."));

    output.ok(&json!({ "id": token_id, "status": "revoked" }))
}

/// The user with this email, or the first owner when no email is given.
pub async fn user_or_owner(email: Option<&str>) -> laravel::Result<Option<User>> {
    match email.filter(|email| !email.is_empty()) {
        Some(email) => User::query().filter(User::email.eq(email)).first().await,
        None => {
            User::query()
                .filter(User::is_owner.eq(true))
                .order_by(User::id.asc())
                .first()
                .await
        }
    }
}
