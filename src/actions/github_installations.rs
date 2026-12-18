//! The writes of the GitHub installations of an organization. An owner or an admin of the
//! organization calls them.

use laravel::model::{create, update};

use crate::integrations::github::app::UserInstallation;
use crate::models::{GithubApp, GithubInstallation, OrganizationId, UserId};

/// Why a claim failed. The text is safe to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimRefused {
    /// Another organization of this instance claimed the installation.
    OtherOrganization,
}

impl ClaimRefused {
    pub fn message(self) -> &'static str {
        match self {
            Self::OtherOrganization => "This GitHub installation belongs to another organization.",
        }
    }
}

/// Links the installation to the organization. One installation links to one organization only.
/// A second claim of the same organization updates the row and makes it active again.
pub async fn claim(
    app: &GithubApp,
    installation: &UserInstallation,
    organization_id: OrganizationId,
    user_id: UserId,
) -> laravel::Result<Result<GithubInstallation, ClaimRefused>> {
    let account_type = match installation.account.account_type.as_deref() {
        Some("Organization") => "Organization",
        _ => "User",
    };
    let selection = match installation.repository_selection.as_deref() {
        Some("all") => "all",
        _ => "selected",
    };
    let existing = GithubInstallation::query()
        .filter(GithubInstallation::github_app_id.eq(app.id) & GithubInstallation::installation_id.eq(installation.id))
        .first()
        .await?;

    match existing {
        Some(row) if row.organization_id != organization_id => Ok(Err(ClaimRefused::OtherOrganization)),
        Some(mut row) => {
            update!(row {
                account_login: installation.account.login.clone(),
                account_type,
                repository_selection: selection,
                suspended_at: None::<laravel::time::Timestamp>,
                removed_at: None::<laravel::time::Timestamp>,
                last_error: None::<String>,
            })
            .await?;

            Ok(Ok(row))
        }
        None => Ok(Ok(create!(GithubInstallation {
            github_app_id: app.id,
            organization_id,
            installation_id: installation.id,
            account_login: installation.account.login.clone(),
            account_type,
            repository_selection: selection,
            created_by_user_id: Some(user_id),
        })
        .await?)),
    }
}

/// Removes the link of the installation to the organization. The app stays installed on GitHub.
pub async fn remove(installation: &GithubInstallation) -> laravel::Result<()> {
    GithubInstallation::query()
        .filter(GithubInstallation::id.eq(installation.id))
        .delete()
        .await?;

    Ok(())
}
