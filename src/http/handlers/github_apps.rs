//! The GitHub App of the instance, from a manifest (`.council/github-integration/PLAN.md`,
//! section 4.3). Only the instance owner can create or remove it, because it holds credentials
//! for the whole instance.
//!
//! - `POST /integrations/github/app` checks the form and keeps a single-use `state`.
//! - `GET /integrations/github/app/create` shows the form that posts the manifest to GitHub.
//! - `GET /integrations/github/app/callback` checks the `state`, changes the `code` into the app
//!   and its secrets, and saves them encrypted.
//! - `DELETE /integrations/github/app/{app}` removes the app.

use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Deserialize;
use serde_json::json;

use crate::actions::github_apps;
use crate::http::handlers::integrations;
use crate::http::middleware::FormActionOrigin;
use crate::http::{github_notice, toast_success};
use crate::integrations::github::app as github_app;
use crate::integrations::github::http::GithubHttp;
use crate::integrations::github::{DEFAULT_API_URL, DEFAULT_WEB_URL, guard, jwt};
use crate::models::{GithubApp, User};
use crate::services::{app_url, github_state};

/// The purpose of the state of the manifest flow.
const PURPOSE: &str = "github_manifest";

/// What to do when the flow stops after GitHub can have created the app. Mothtrap has no keys for
/// that app, and its name is taken.
const DELETE_THEN_START_AGAIN: &str = "If GitHub already created the app, delete it on GitHub: open Settings, Developer settings, GitHub Apps. Then start again.";

#[laravel::input]
#[validate(authenticated)]
pub struct NewGithubApp {
    #[validate(required, one_of("user", "organization"))]
    pub account_type: String,
    #[validate(
        max_length(39),
        regex(r"\A[A-Za-z0-9](?:[A-Za-z0-9\-]{0,38})\z")
            .message("Type the GitHub name of the organization, for example acme."),
    )]
    pub organization: Option<String>,
    #[validate(max_length(255))]
    pub host: Option<String>,
    #[validate(required, max_length(34))]
    pub name: String,
    #[validate(required)]
    pub public: bool,
}

#[laravel::query]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
}

#[derive(Deserialize)]
pub struct AppParam {
    app: i64,
}

/// `POST /integrations/github/app`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(form): Valid<NewGithubApp>,
) -> laravel::Result<Redirect> {
    owner_only(&user)?;

    let organization = match form.account_type.as_str() {
        "organization" => match form
            .organization
            .as_deref()
            .map(str::trim)
            .filter(|login| !login.is_empty())
        {
            Some(login) => Some(login.to_owned()),
            None => invalid!(organization => "Type the GitHub name of the organization."),
        },
        _ => None,
    };
    let (web_url, api_url) = match form.host.as_deref().map(str::trim).filter(|host| !host.is_empty()) {
        None => (DEFAULT_WEB_URL.to_owned(), DEFAULT_API_URL.to_owned()),
        Some(host) => {
            let http = laravel::resolve::<GithubHttp>().await?;

            match guard::enterprise_urls(&http, host).await {
                Ok(urls) => urls,
                Err(refused) => invalid!(host => refused.0),
            }
        }
    };
    let existing = GithubApp::query()
        .filter(GithubApp::web_url.eq(web_url.as_str()))
        .first()
        .await?;

    if existing.as_ref().is_some_and(is_readable) {
        invalid!(host => "This host already has a GitHub App. Remove it first.");
    }

    github_state::issue(
        &session,
        PURPOSE,
        user.id,
        None,
        json!({
            "web_url": web_url,
            "api_url": api_url,
            "organization": organization,
            "name": form.name.trim(),
            "public": form.public,
        }),
    );

    Ok(redirect!(create))
}

/// `GET /integrations/github/app/create`: the form that posts the manifest to GitHub.
pub async fn create(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Response> {
    owner_only(&user)?;

    let Some(pending) = github_state::peek(&session, PURPOSE, user.id) else {
        // Back from GitHub after a setup that finished also comes here.
        if !has_readable_app().await? {
            github_notice(
                "destructive",
                "The setup of the GitHub App expired.",
                "Start again. The setup is valid for 10 minutes.",
            )?;
        }

        return Ok(redirect!(integrations::index).into_response());
    };
    let data = pending.data;
    let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
    let web_url = text("web_url");
    let organization = data["organization"].as_str();
    let manifest = github_app::manifest(&text("name"), data["public"].as_bool().unwrap_or(false));
    let reachable = manifest["hook_attributes"]["active"].as_bool().unwrap_or(false);

    let mut response = inertia::render(
        "integrations/GithubManifest",
        props! {
            action => github_app::new_app_url(&web_url, organization, &pending.value),
            manifest => manifest.to_string(),
            details => json!({
                "host": crate::models::host_of(&web_url),
                "organization": organization,
                "name": text("name"),
                "reachable": reachable,
                "return_url": app_url::root(),
            }),
            permissions => github_app::PERMISSIONS
                .iter()
                .map(|permission| json!({
                    "name": permission.name,
                    "access": permission.access,
                    "reason": permission.reason,
                }))
                .collect::<Vec<_>>(),
            expires_in => pending.expires_in,
        },
    )
    .into_response();
    response.extensions_mut().insert(FormActionOrigin(web_url));

    Ok(response)
}

/// `GET /integrations/github/app/callback`: GitHub sends the browser here with a `code`.
pub async fn callback(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(query): Query<CallbackQuery>,
) -> laravel::Result<Redirect> {
    owner_only(&user)?;

    let Some(data) = github_state::take(&session, PURPOSE, query.state.as_deref(), user.id, None) else {
        // A reload of this URL after a setup that finished also comes here.
        if !has_readable_app().await? {
            github_notice(
                "destructive",
                "The setup of the GitHub App expired or is not valid.",
                format!("The setup is valid for 10 minutes and works one time. {DELETE_THEN_START_AGAIN}"),
            )?;
        }

        return Ok(redirect!(integrations::index));
    };
    let Some(code) = query.code.filter(|code| is_code(code)) else {
        github_notice("destructive", "GitHub sent no valid code.", DELETE_THEN_START_AGAIN)?;

        return Ok(redirect!(integrations::index));
    };
    let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
    let (web_url, api_url) = (text("web_url"), text("api_url"));

    match github_app::convert_manifest(&web_url, &api_url, &code).await {
        Ok(conversion) => {
            github_apps::save(conversion, &web_url, &api_url, user.id).await?;
            toast_success("GitHub App created. Next, install it on your repositories.")?;
        }
        Err(error) => {
            tracing::warn!(error = %error, "The GitHub App manifest conversion failed.");
            github_notice(
                "destructive",
                "Mothtrap did not get the keys of the new GitHub App.",
                format!("{error} {DELETE_THEN_START_AGAIN}"),
            )?;
        }
    }

    Ok(redirect!(integrations::index))
}

/// `DELETE /integrations/github/app/{app}`.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(AppParam { app }): Params<AppParam>,
) -> laravel::Result<Redirect> {
    owner_only(&user)?;

    let app = GithubApp::find(app).await?.or_abort(StatusCode::NOT_FOUND)?;
    github_apps::remove(&app).await?;
    toast_success("GitHub App removed. Delete the app in the settings of GitHub too.")?;

    Ok(Redirect::back())
}

/// Whether the instance has an app that works.
async fn has_readable_app() -> laravel::Result<bool> {
    Ok(GithubApp::query().get().await?.iter().any(is_readable))
}

/// Whether `APP_KEY` reads the credentials and the private key is valid.
fn is_readable(app: &GithubApp) -> bool {
    app.read_credentials()
        .is_ok_and(|credentials| jwt::is_readable(&credentials.private_key))
}

/// The instance owner only. An admin of an organization gets 403 too.
fn owner_only(user: &User) -> laravel::Result<()> {
    if user.is_owner {
        Ok(())
    } else {
        Err(laravel::abort(StatusCode::FORBIDDEN))
    }
}

/// A code of GitHub: letters, digits, `_` and `-`, at most 128 characters.
fn is_code(code: &str) -> bool {
    (1..=128).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}
