//! `user:list` and `user:password`: the users of the instance, and a one-time
//! link that sets a new password with no email. No command takes or shows a password.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::actions::two_factor;
use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_OK, Output};
use crate::console::projects::text;
use crate::models::User;
use crate::services::{sso, users};

/// List the users of this instance.
#[command("user:list")]
pub async fn user_list(
    /// Show only the users whose name or email contains this text.
    #[arg(long)]
    search: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "user:list", json);
    let found = users::search(search.as_deref().unwrap_or_default(), None).await?;
    let list = users::describe(&found).await?;

    if output.wants_json() {
        return output.ok(&json!({ "users": list }));
    }

    if list.is_empty() {
        output.note("No user matches.");

        return Ok(EXIT_OK);
    }

    let rows: Vec<[String; 6]> = list
        .iter()
        .map(|user| {
            let organizations = user["organizations"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| format!("{} ({})", text(&item["name"]), text(&item["role"])))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();

            [
                user["id"].to_string(),
                text(&user["name"]),
                text(&user["email"]),
                if user["is_owner"] == Value::Bool(true) {
                    "yes"
                } else {
                    "no"
                }
                .to_owned(),
                organizations,
                text(&user["created_at"]).chars().take(10).collect(),
            ]
        })
        .collect();

    output
        .console
        .table(["ID", "Name", "Email", "Owner", "Organizations", "Created"], rows);

    Ok(EXIT_OK)
}

/// Make a one-time link that sets a new password for a user, without email.
#[command("user:password")]
pub async fn user_password(
    /// The email of the user.
    email: String,
    /// Turn off two-factor authentication for a user who lost the device.
    #[arg(long)]
    reset_two_factor: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "user:password", json);
    let Some(mut user) = User::query().filter(User::email.eq(&email)).first().await? else {
        return output.fail(
            EXIT_BAD_INPUT,
            "user_not_found",
            &format!("No user has the email {email}."),
            "Run mothtrap user:list to find the email.",
        );
    };

    if reset_two_factor {
        two_factor::disable(&mut user).await?;
    }

    if !sso::can_use_password(&user) {
        return output.fail(
            EXIT_BAD_INPUT,
            "single_sign_on",
            &format!(
                "{} logs in with single sign-on. Only an instance owner can use a password.",
                user.email
            ),
            "To let each user log in with a password again, remove the OIDC_* variables and restart Mothtrap.",
        );
    }

    let url = users::reset_link(&user).await?;
    let minutes = users::RESET_MINUTES;

    if !output.wants_json() {
        output.note(format!(
            "Give this link to {}. It sets a new password one time and expires in {minutes} minutes:",
            user.email
        ));
        output.line(format!("  {url}"));

        if reset_two_factor {
            output.warn("Two-factor authentication is off. The user can turn it on again in the settings.");
        }
    }

    output.ok(&json!({
        "user": { "id": user.id, "email": user.email },
        "reset_url": url,
        "expires_in_minutes": minutes,
        "two_factor_reset": reset_two_factor,
    }))
}
