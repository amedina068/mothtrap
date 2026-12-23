//! `GET /integrations`: the GitHub App of the instance, the GitHub installations of the
//! organization, the count of the projects with a picked repository, and the Linear connection of the
//! organization. Each member reads the page. The instance owner creates
//! or removes the app. An owner or an admin of the organization connects or removes an
//! installation and the Linear key. No prop holds a secret: the Linear key shows as its last 4
//! characters only.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::integrations::github::{app, jwt};
use crate::models::{GithubApp, GithubInstallation, OrganizationIntegration, Role, User};
use crate::queries::repository_links;
use crate::services::app_url;
use crate::services::current_organization::Membership;
use crate::support::utc;

pub async fn index(Authenticated(user): Authenticated<User>, membership: Membership) -> laravel::Result<Page> {
    let apps = GithubApp::query().order_by(GithubApp::id.asc()).get().await?;
    let installations = GithubInstallation::query()
        .filter(GithubInstallation::organization_id.eq(membership.organization.id))
        .order_by(GithubInstallation::id.asc())
        .get()
        .await?;

    let installation_rows: Vec<Value> = installations
        .iter()
        .map(|installation| {
            let web_url = apps
                .iter()
                .find(|app| app.id == installation.github_app_id)
                .map_or(crate::integrations::github::DEFAULT_WEB_URL, |app| app.web_url.as_str());

            installation_row(installation, web_url)
        })
        .collect();
    let linear = OrganizationIntegration::linear_for(membership.organization.id).await?;

    Ok(inertia::render(
        "integrations/Index",
        props! {
            github => json!({
                "apps": apps.iter().map(app_row).collect::<Vec<_>>(),
                "installations": installation_rows,
                "reachable": app::github_can_reach_instance(),
                "default_name": app::default_name(),
                "return_url": app_url::root(),
                "projects": repository_links::progress(membership.organization.id).await?,
            }),
            linear => linear.as_ref().map(linear_row),
            can => json!({
                "create_app": user.is_owner,
                "connect": membership.has_role(Role::Admin),
            }),
        },
    ))
}

fn app_row(github: &GithubApp) -> Value {
    let readable = github
        .read_credentials()
        .is_ok_and(|credentials| jwt::is_readable(&credentials.private_key));

    json!({
        "id": github.id,
        "web_url": github.web_url,
        "host": github.host(),
        "slug": github.slug,
        "html_url": format!("{}/apps/{}", github.web_url, github.slug),
        "owner_login": github.owner_login,
        "owner_type": github.owner_type,
        "is_enterprise": !github.is_github_com(),
        "webhook_active": github.webhook_active,
        "last_webhook_at": utc::iso_opt(github.last_webhook_at),
        "readable": readable,
    })
}

fn linear_row(row: &OrganizationIntegration) -> Value {
    let settings = row.linear_settings();
    let last_error = match row.read_linear_config() {
        Ok(_) => row.last_error.clone(),
        Err(_) => Some("Mothtrap cannot read the stored key. Paste the key again.".to_owned()),
    };

    json!({
        "workspace": row.display_name,
        "url_key": settings.url_key,
        "viewer_name": settings.viewer_name,
        "key_last4": settings.key_last4,
        "default_team_id": settings.default_team_id,
        "teams": settings.teams,
        "last_error": last_error,
        "connected_at": utc::iso_opt(row.created_at),
    })
}

fn installation_row(installation: &GithubInstallation, web_url: &str) -> Value {
    let state = if installation.removed_at.is_some() {
        "removed"
    } else if installation.suspended_at.is_some() {
        "suspended"
    } else {
        "active"
    };
    let settings_url = if installation.account_type == "Organization" {
        format!(
            "{web_url}/organizations/{}/settings/installations/{}",
            installation.account_login, installation.installation_id
        )
    } else {
        format!("{web_url}/settings/installations/{}", installation.installation_id)
    };

    json!({
        "id": installation.id,
        "app_id": installation.github_app_id,
        "account_login": installation.account_login,
        "account_type": installation.account_type,
        "repository_selection": installation.repository_selection,
        "state": state,
        "settings_url": settings_url,
    })
}
