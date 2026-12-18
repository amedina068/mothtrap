use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{OrganizationId, UserId};

/// An installation of a GitHub App, linked to one Mothtrap organization. The install step checks
/// with the GitHub login of the admin that the installation is theirs before it saves the row.
#[model]
pub struct GithubInstallation {
    pub id: i64,
    pub github_app_id: i64,
    pub organization_id: OrganizationId,
    /// The id of the installation on GitHub.
    pub installation_id: i64,
    pub account_login: String,
    /// `User` or `Organization`.
    pub account_type: String,
    /// `all` or `selected`.
    #[default]
    pub repository_selection: String,
    pub suspended_at: Option<Timestamp>,
    pub removed_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub created_by_user_id: Option<UserId>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl GithubInstallation {
    /// Whether Mothtrap can call GitHub for this installation.
    pub fn is_active(&self) -> bool {
        self.removed_at.is_none() && self.suspended_at.is_none()
    }
}
