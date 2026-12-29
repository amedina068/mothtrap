//! The first-run page of a self-hosted instance. It creates the owner account, the organization
//! and the first project.
//!
//! The page shows the form only for the correct setup token. Without the token, it tells the
//! operator where to find the setup URL. After the first user exists, `GET` sends the visitor to
//! the login page and `POST` answers 404.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde_json::json;

use crate::actions::create_instance_owner::{self, NewOwner};
use crate::http::handlers::{dashboard, first_event, project_keys};
use crate::models::{Project, User};
use crate::queries;
use crate::services::mcp_connect::container;
use crate::services::{current_organization, instance_setup, password_rules};

const SESSION_TOKEN: &str = "setup_token";

const SESSION_TOKEN_WRONG: &str = "setup_token_wrong";

const NO_STORE: &str = "no-store, private";

/// The commands that print the setup URL. `docker exec` needs no folder and no Compose file, and each
/// documented install gives its container the same name.
fn setup_url_commands() -> [(&'static str, String); 2] {
    [
        (
            "Docker or Docker Compose",
            format!("docker exec {} mothtrap setup-url", container()),
        ),
        ("Without Docker", "mothtrap setup-url".to_owned()),
    ]
}

#[laravel::query]
pub struct SetupQuery {
    pub token: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct SetupForm {
    pub token: Option<String>,
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email))]
    pub email: String,
    #[validate(required, password)]
    pub password: Password,
    /// The page does not ask for the two names. A script can send them.
    #[validate(max_length(255))]
    pub organization: Option<String>,
    #[validate(max_length(255))]
    pub project: Option<String>,
}

/// `GET /setup`. A browser or a proxy must not keep a copy of a setup page.
pub async fn show(session: Session, Query(query): Query<SetupQuery>) -> laravel::Result<Response> {
    if !instance_setup::is_needed().await? {
        let redirect =
            Redirect::to("/login").with("status", "This instance is already set up. Log in with your account.");

        return Ok(redirect.into_response().with_header("cache-control", NO_STORE));
    }

    // The setup URL brings the token. Keep it in the session and send the browser to /setup, so the
    // token is not in the address bar, the history or the Referer of a later request.
    if let Some(token) = query.token {
        let token = token_from(&token);

        if !token.is_empty() {
            session.forget(SESSION_TOKEN);
        }

        if instance_setup::token_matches(&token)? {
            session.put(SESSION_TOKEN, &token);
        } else if !token.is_empty() {
            session.flash(SESSION_TOKEN_WRONG, true);
        }

        return Ok(redirect!(show).into_response().with_header("cache-control", NO_STORE));
    }

    let token = session.get::<String>(SESSION_TOKEN).unwrap_or_default();
    let commands: Vec<_> = setup_url_commands()
        .into_iter()
        .map(|(label, command)| json!({ "label": label, "command": command }))
        .collect();

    // The token stays on the server. The page only knows if it is valid.
    let page = inertia::render(
        "auth/Setup",
        props! {
            tokenIsValid => instance_setup::token_matches(&token)?,
            tokenWasWrong => session.get::<bool>(SESSION_TOKEN_WRONG).unwrap_or(false),
            setupUrlCommands => commands,
            passwordRules => password_rules::for_password_managers(),
            passwordHint => password_rules::for_people(),
        },
    );

    Ok(page.into_response().with_header("cache-control", NO_STORE))
}

/// `POST /setup`. A token in the body (a script, or an old form) comes first. Else the form uses
/// the token that the setup URL put in the session.
pub async fn store(auth: Auth<User>, form: ValidRequest<SetupForm>) -> laravel::Result<Response> {
    if !instance_setup::is_needed().await? {
        laravel::abort!(StatusCode::NOT_FOUND);
    }

    let session = form.request().session()?.clone();
    let token = form
        .token
        .clone()
        .unwrap_or_else(|| session.get::<String>(SESSION_TOKEN).unwrap_or_default());

    if !instance_setup::token_matches(&token)? {
        invalid!(token => "The setup token is not correct. Copy the setup URL from the log of the container, or run mothtrap setup-url.");
    }

    password_rules::refuse_common(&form.password, &form.email).await?;

    let owner = Box::pin(create_instance_owner::create_first_owner(NewOwner {
        name: form.name.clone(),
        email: form.email.clone(),
        password: form.password.clone(),
        organization: form.organization.clone(),
        project: form.project.clone(),
    }))
    .await?;

    // Another request created the first account while this one waited.
    let Some(first) = owner else {
        laravel::abort!(StatusCode::NOT_FOUND);
    };
    let owner = first.user;

    // Login gives the session a new id.
    auth.login(&owner).await?;
    session.forget(SESSION_TOKEN);
    // The first-run page shows the new server key one time.
    project_keys::flash_server_token(&first.server_key.key, &first.server_key.value)?;

    // The first-run page of the first project shows the Mothtrap URL, the keys and the SDK snippets.
    let redirect = match first_project(&owner).await? {
        Some(project) => redirect!(first_event::show, &project),
        None => redirect!(dashboard::show),
    };

    Ok(redirect.into_response().with_header("cache-control", NO_STORE))
}

/// `GET` and `POST /register`. There is no public sign-up: a new instance sends the visitor to the
/// setup page, and later the route answers 404.
pub async fn register() -> laravel::Result<Redirect> {
    if instance_setup::is_needed().await? {
        return Ok(Redirect::to("/setup"));
    }

    laravel::abort!(StatusCode::NOT_FOUND);
}

/// The first project of the organization of the new owner.
async fn first_project(owner: &User) -> laravel::Result<Option<Project>> {
    let Some(membership) = current_organization::for_user(owner).await? else {
        return Ok(None);
    };

    queries::projects::first_of_organization(membership.organization.id).await
}

/// An operator can paste the full setup URL into the token field, so this also reads the token
/// from a URL.
fn token_from(value: &str) -> String {
    let value = value.trim();

    match value.split_once("token=") {
        Some((_, rest)) => rest.split('&').next().unwrap_or_default().to_owned(),
        None => value.to_owned(),
    }
}
