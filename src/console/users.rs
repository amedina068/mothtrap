//! `user:list`, `user:password` and `user:sso`: the users of the instance, a one-time link that sets
//! a new password with no email, and a new link to the identity provider. No command takes or shows
//! a password.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::actions::{sso_login, two_factor};
use crate::config::sso::Setup;
use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_CONFLICT, EXIT_OK, Output};
use crate::console::projects::text;
use crate::mcp::args::is_email;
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

    let rows: Vec<[String; 7]> = list
        .iter()
        .map(|user| {
            let yes_or_no = |name: &str| if user[name] == true { "yes" } else { "no" }.to_owned();

            [
                user["id"].to_string(),
                text(&user["name"]),
                text(&user["email"]),
                yes_or_no("email_verified"),
                yes_or_no("is_owner"),
                organizations_of(user),
                text(&user["created_at"]).chars().take(10).collect(),
            ]
        })
        .collect();

    output.console.table(
        ["ID", "Name", "Email", "Verified", "Owner", "Organizations", "Created"],
        rows,
    );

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

    let can_use_password = sso::can_use_password(&user);

    if !can_use_password && !reset_two_factor {
        return output.fail(
            EXIT_BAD_INPUT,
            "single_sign_on",
            &format!(
                "{} logs in with single sign-on. Only an instance owner can use a password.",
                user.email
            ),
            &format!(
                "If the user cannot log in, run mothtrap user:sso {}. To let each user log in with a password again, remove the OIDC_* variables. {}",
                user.email,
                sso::APPLY_VARIABLES
            ),
        );
    }

    if reset_two_factor {
        two_factor::disable(&mut user).await?;
    }

    if !can_use_password {
        output.note(format!(
            "Two-factor authentication is off for {}. The user logs in with single sign-on, so this command makes no password link.",
            user.email
        ));

        return output.ok(&json!({
            "user": { "id": user.id, "email": user.email },
            "reset_url": null,
            "expires_in_minutes": null,
            "two_factor_reset": true,
        }));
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

/// The organizations of a described user with the roles, on one line.
fn organizations_of(user: &Value) -> String {
    user["organizations"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| format!("{} ({})", text(&item["name"]), text(&item["role"])))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Let a user link to the identity provider again at the next login.
#[command("user:sso")]
pub async fn user_sso(
    /// The email of the user in Mothtrap.
    email: String,
    /// The email of the user at the identity provider, when it is another one.
    #[arg(long = "email", value_name = "EMAIL")]
    new_email: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "user:sso", json);
    let Setup::On { issuer, .. } = sso::setup() else {
        return output.fail(
            EXIT_BAD_INPUT,
            "single_sign_on_off",
            "Single sign-on is off.",
            "Run mothtrap doctor. The check sso says why it is off.",
        );
    };
    let new_email = new_email.map(|email| email.trim().to_owned());

    if new_email
        .as_deref()
        .is_some_and(|email| !is_email(email) || email.len() > 255)
    {
        return output.fail(
            EXIT_BAD_INPUT,
            "invalid_email",
            "The value of --email is not an email address.",
            "Use the email of the user at the identity provider.",
        );
    }

    let Some(user) = users::find_by_email(&email).await? else {
        return output.fail(
            EXIT_BAD_INPUT,
            "user_not_found",
            &format!("No user has the email {email}."),
            "Run mothtrap user:list to find the email.",
        );
    };
    let Some(changed) = sso_login::let_link_again(user.id, &issuer, new_email.as_deref()).await? else {
        return output.fail(
            EXIT_CONFLICT,
            "email_in_use",
            "Another user has this email.",
            &format!(
                "If that user is a second, empty account of the same person, run mothtrap user:sso {} --email=<an address that nobody uses>. Then run this command again, and remove the second account on the Members page. Read \"A person with two accounts\" in docs/sso.md.",
                new_email.as_deref().unwrap_or("<email>")
            ),
        );
    };

    let described = users::describe(std::slice::from_ref(&changed.user)).await?.remove(0);
    let (tokens_ended, tokens_kept) = if changed.access_ended {
        (changed.tokens, 0)
    } else {
        (0, changed.tokens)
    };

    if !output.wants_json() {
        output.note(format!(
            "The next login of {} at {issuer} links to this account.",
            changed.user.email
        ));
        output.line(format!("  Name:          {}", changed.user.name));
        output.line(format!("  Organizations: {}", organizations_of(&described)));
        output.line(format!(
            "  Created:       {}",
            text(&described["created_at"]).chars().take(10).collect::<String>()
        ));
        output.line(if changed.identity_removed {
            "  Mothtrap removed the old identity of the user."
        } else {
            "  The user had no identity of this provider."
        });
        let tokens = match changed.tokens {
            1 => "1 API token".to_owned(),
            count => format!("{count} API tokens"),
        };
        output.line(if changed.access_ended {
            format!("  Mothtrap did not verify the email before. The sessions, the device logins and {tokens} ended.")
        } else {
            format!("  The sessions and {tokens} of the user stay.")
        });
        output.line(
            "  The email counts as verified now. Make sure that this account belongs to the person with this email.",
        );
    }

    output.ok(&json!({
        "user": {
            "id": changed.user.id,
            "name": changed.user.name,
            "email": changed.user.email,
            "organizations": described["organizations"],
            "created_at": described["created_at"],
        },
        "issuer": issuer,
        "identity_removed": changed.identity_removed,
        "email_changed": changed.email_changed,
        "sessions_ended": changed.access_ended,
        "tokens_ended": tokens_ended,
        "tokens_kept": tokens_kept,
    }))
}
