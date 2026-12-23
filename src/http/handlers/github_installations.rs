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
use crate::http::{github_notice, toast_error, toast_success};
use crate::integrations::github::app as github_app;
use crate::models::{GithubApp, GithubInstallation, User};
use crate::services::github_state;

/// The purpose of the state of the install step.
const PURPOSE: &str = "github_install";

/// What to do when GitHub installed the app and Mothtrap has no row for it. GitHub installs the app
/// before it asks for the authorization, and it shows no Install button for an installed app. The
/// Integrations page shows the same text in step 2.
const IF_INSTALLED: &str = "If GitHub shows no Install button, the app is already installed on that account. If no other Mothtrap organization uses it, open its settings on GitHub, select Uninstall, then select Connect GitHub again.";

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
    /// The OAuth error of GitHub, for example `access_denied`.
    pub error: Option<String>,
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

    // A person who is not an owner of the GitHub organization asks for the app. No installation
    // exists yet, so the state stays for a later return.
    if query.setup_action.as_deref() == Some("request") {
        github_notice(
            "info",
            "An owner of the GitHub organization must approve the app.",
            format!(
                "GitHub sent the request to the owners. An approval on GitHub does not connect Mothtrap. Ask an owner of the GitHub organization to log in to Mothtrap as an admin of this organization and select Connect GitHub. {IF_INSTALLED}"
            ),
        )?;

        return Ok(redirect!(integrations::index));
    }

    let Some(data) = github_state::take(
        &session,
        PURPOSE,
        query.state.as_deref(),
        user.id,
        Some(organization_id),
    ) else {
        github_notice(
            "destructive",
            "Mothtrap did not connect the GitHub installation.",
            format!(
                "The step expired, or it did not start on this page. Select Connect GitHub and finish within 10 minutes. {IF_INSTALLED}"
            ),
        )?;

        return Ok(redirect!(integrations::index));
    };

    if query.error.as_deref() == Some("access_denied") {
        github_notice(
            "destructive",
            "You did not authorize the app on GitHub.",
            format!(
                "Mothtrap needs the authorization one time, to make sure that the installation is yours. Select Connect GitHub, then authorize the app. {IF_INSTALLED}"
            ),
        )?;

        return Ok(redirect!(integrations::index));
    }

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
        github_notice(
            "destructive",
            "GitHub sent no installation or no authorization code.",
            format!("Select Connect GitHub, select the repositories, then authorize the app. {IF_INSTALLED}"),
        )?;

        return Ok(redirect!(integrations::index));
    };
    let Some(app) = GithubApp::find(data["app_id"].as_i64().unwrap_or_default()).await? else {
        github_notice(
            "destructive",
            "The GitHub App does not exist any more.",
            "The instance owner removed it. The owner must create the GitHub App again.",
        )?;

        return Ok(redirect!(integrations::index));
    };

    let installations = match github_app::user_installations(&app, &code).await {
        Ok(installations) => installations,
        Err(error) => {
            tracing::warn!(error = %error, "The GitHub install step failed.");
            github_notice(
                "destructive",
                "GitHub did not confirm the installation.",
                format!("{error} Select Connect GitHub to try again. {IF_INSTALLED}"),
            )?;

            return Ok(redirect!(integrations::index));
        }
    };
    let Some(installation) = installations
        .iter()
        .find(|installation| installation.id == installation_id && installation.app_id == app.app_id)
    else {
        github_notice(
            "destructive",
            "GitHub did not list this installation for your GitHub account.",
            format!(
                "Log in to GitHub with the account that installed the app. Then select Connect GitHub again. {IF_INSTALLED}"
            ),
        )?;

        return Ok(redirect!(integrations::index));
    };

    match github_installations::claim(&app, installation, organization_id, user.id).await? {
        Ok(row) => toast_success(format!(
            "GitHub connected: {}. Next, pick the repository of each project.",
            row.account_login
        ))?,
        Err(refused) => github_notice(
            "destructive",
            refused.message(),
            "One installation links to one organization. Remove it from the other organization first, or install the app on another GitHub account.",
        )?,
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
