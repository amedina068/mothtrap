//! The GitHub installations of the organization (`.council/github-integration/PLAN.md`, section
//! 4.4). An owner or an admin of the organization connects or removes them.
//!
//! - `GET /integrations/github/installations/create` keeps a single-use `state` and sends the
//!   browser to the install page of the app on GitHub.
//! - `GET /integrations/github/setup` is the page that GitHub sends the browser back to. It checks
//!   the `state`, then lists the installations of the GitHub user with the OAuth `code`. The list
//!   must hold the installation id, so a forged id is refused.
//! - `DELETE /integrations/github/installations/{installation}` removes the link to the
//!   organization.

use laravel::inertia::{self, HttpResponse};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::actions::github_installations;
use crate::http::access::OrganizationManager;
use crate::http::handlers::integrations;
use crate::http::{toast_error, toast_success};
use crate::integrations::github::app as github_app;
use crate::models::{GithubApp, GithubInstallation, User};
use crate::services::github_state;

/// The purpose of the state of the install step.
const PURPOSE: &str = "github_install";

#[laravel::query]
pub struct CreateQuery {
    pub app: Option<i64>,
}

#[laravel::query]
pub struct SetupQuery {
    pub installation_id: Option<String>,
    pub setup_action: Option<String>,
    pub code: Option<String>,
    pub state: Option<String>,
}

#[derive(Deserialize)]
pub struct InstallationParam {
    installation: i64,
}

/// `GET /integrations/github/installations/create`.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    manager: OrganizationManager,
    session: Session,
    Query(query): Query<CreateQuery>,
) -> laravel::Result<HttpResponse> {
    let app = match query.app {
        Some(id) => GithubApp::find(id).await?,
        None => GithubApp::query().order_by(GithubApp::id.asc()).first().await?,
    };
    let Some(app) = app else {
        toast_error("Ask the instance owner to create the GitHub App.")?;

        return inertia::location(laravel::url::route!(integrations::index)?);
    };

    if app.read_credentials().is_err() {
        toast_error(
            "Mothtrap cannot read the credentials of the GitHub App. Ask the instance owner to create it again.",
        )?;

        return inertia::location(laravel::url::route!(integrations::index)?);
    }

    let state = github_state::issue(
        &session,
        PURPOSE,
        user.id,
        Some(manager.organization.id),
        json!({ "app_id": app.id }),
    );

    inertia::location(github_app::install_url(&app, &state))
}

/// `GET /integrations/github/setup`: GitHub sends the browser here after the install.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    manager: OrganizationManager,
    session: Session,
    Query(query): Query<SetupQuery>,
) -> laravel::Result<Redirect> {
    let organization_id = manager.organization.id;
    let Some(data) = github_state::take(
        &session,
        PURPOSE,
        query.state.as_deref(),
        user.id,
        Some(organization_id),
    ) else {
        toast_error("Start the install from the Integrations page of Mothtrap.")?;

        return Ok(redirect!(integrations::index));
    };
    let installation_id = query
        .installation_id
        .as_deref()
        .and_then(|id| id.trim().parse::<i64>().ok())
        .filter(|id| *id > 0);
    let code = query.code.filter(|code| {
        (1..=128).contains(&code.len())
            && code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    });
    let (Some(installation_id), Some(code)) = (installation_id, code) else {
        toast_error("GitHub sent no installation or no authorization code. Start the install again.")?;

        return Ok(redirect!(integrations::index));
    };
    let Some(app) = GithubApp::find(data["app_id"].as_i64().unwrap_or_default()).await? else {
        toast_error("The GitHub App does not exist any more.")?;

        return Ok(redirect!(integrations::index));
    };

    let installations = match github_app::user_installations(&app, &code).await {
        Ok(installations) => installations,
        Err(error) => {
            tracing::warn!(error = %error, "The GitHub install step failed.");
            toast_error(format!("GitHub did not confirm the installation. {error}"))?;

            return Ok(redirect!(integrations::index));
        }
    };
    let Some(installation) = installations
        .iter()
        .find(|installation| installation.id == installation_id && installation.app_id == app.app_id)
    else {
        toast_error("GitHub did not list this installation for your GitHub account.")?;

        return Ok(redirect!(integrations::index));
    };

    match github_installations::claim(&app, installation, organization_id, user.id).await? {
        Ok(row) => toast_success(format!("GitHub connected: {}.", row.account_login))?,
        Err(refused) => toast_error(refused.message())?,
    }

    Ok(redirect!(integrations::index))
}

/// `DELETE /integrations/github/installations/{installation}`.
pub async fn destroy(
    Params(InstallationParam { installation }): Params<InstallationParam>,
    manager: OrganizationManager,
) -> laravel::Result<Redirect> {
    let installation = GithubInstallation::find(installation)
        .await?
        .filter(|installation| installation.organization_id == manager.organization.id)
        .or_abort(StatusCode::NOT_FOUND)?;

    github_installations::remove(&installation).await?;
    toast_success(format!(
        "GitHub installation {} removed. To remove the app from GitHub, open the settings of the installation on GitHub.",
        installation.account_login
    ))?;

    Ok(Redirect::back())
}
