use std::fmt;

use laravel::crypt;
use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{OrganizationId, TicketProvider, UserId};

/// A tracker that an organization connected with a key: Linear or Shortcut. An organization has one
/// row for each provider.
///
/// `config` holds the encrypted JSON of [`LinearConfig`] or [`ShortcutConfig`] (`APP_KEY`, the format
/// of `laravel::crypt::encrypt`). The column stays a plain text field, so a lost `APP_KEY` does not
/// stop the load of the row: [`OrganizationIntegration::read_config`] then gives an error, and the
/// Integrations page asks for the key again. Never send the column or its plain text in a prop, a
/// log or an MCP answer.
#[model]
pub struct OrganizationIntegration {
    pub id: i64,
    pub organization_id: OrganizationId,
    /// The tracker: [`TicketProvider::as_str`].
    pub provider: String,
    #[serde(skip)]
    pub config: String,
    /// The name of the workspace in the tracker.
    pub display_name: String,
    /// The settings of the provider: [`LinearSettings`] or [`ShortcutSettings`].
    #[default]
    pub settings: Json<Value>,
    /// Why the last call failed, for example "Linear refused the key (401).".
    pub last_error: Option<String>,
    pub created_by_user_id: Option<UserId>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The secret of a Linear connection. `Debug` shows no value.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearConfig {
    pub api_key: String,
}

impl fmt::Debug for LinearConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LinearConfig([redacted])")
    }
}

/// One team of a Linear workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearTeam {
    pub id: String,
    pub key: String,
    pub name: String,
}

/// The settings of a Linear connection. They hold no secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinearSettings {
    /// The URL key of the workspace: `https://linear.app/<url_key>`.
    pub url_key: String,
    /// The name of the person who made the key. Linear shows this person as the author of each
    /// ticket.
    pub viewer_name: String,
    /// The last 4 characters of the key.
    pub key_last4: String,
    /// The team of a new ticket.
    pub default_team_id: Option<String>,
    /// The teams of the workspace at the last check of the key, sorted by name.
    pub teams: Vec<LinearTeam>,
}

impl LinearSettings {
    /// The default team, when it is in the list.
    pub fn default_team(&self) -> Option<&LinearTeam> {
        let id = self.default_team_id.as_deref()?;

        self.teams.iter().find(|team| team.id == id)
    }
}

/// The secret of a Shortcut connection. `Debug` shows no value.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutConfig {
    pub api_token: String,
}

impl fmt::Debug for ShortcutConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ShortcutConfig([redacted])")
    }
}

/// One team of a Shortcut workspace, with the state that its new stories get.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutTeam {
    pub id: String,
    pub name: String,
    /// The default state of the workflow of the team.
    pub workflow_state_id: i64,
}

/// The settings of a Shortcut connection. They hold no secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSettings {
    /// The URL slug of the workspace: `https://app.shortcut.com/<url_slug>`.
    pub url_slug: String,
    /// The name of the person who made the token. Shortcut shows this person as the requester of
    /// each story.
    pub member_name: String,
    /// The last 4 characters of the token.
    pub token_last4: String,
    /// The team of a new story. `None` gives a story with no team.
    pub default_team_id: Option<String>,
    /// The state of a new story with no team: the default state of the default workflow.
    pub workflow_state_id: i64,
    /// The teams of the workspace at the last check of the token, sorted by name.
    pub teams: Vec<ShortcutTeam>,
}

impl ShortcutSettings {
    /// The team of a new story, when there is one.
    pub fn default_team(&self) -> Option<&ShortcutTeam> {
        let id = self.default_team_id.as_deref()?;

        self.teams.iter().find(|team| team.id == id)
    }
}

/// `APP_KEY` cannot read the stored key. An admin must paste the key again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigUnreadable;

impl OrganizationIntegration {
    /// The connection of the organization to the tracker.
    pub async fn for_provider(
        organization_id: OrganizationId,
        provider: TicketProvider,
    ) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::organization_id.eq(organization_id) & Self::provider.eq(provider.as_str()))
            .first()
            .await
    }

    /// The encrypted text of the config, for the `config` column.
    pub fn encrypt_config<C: Serialize>(config: &C) -> laravel::Result<String> {
        crypt::encrypt(config)
    }

    /// The decrypted config, for example a [`LinearConfig`].
    pub fn read_config<C: DeserializeOwned>(&self) -> Result<C, ConfigUnreadable> {
        crypt::decrypt(&self.config).map_err(|_| ConfigUnreadable)
    }

    /// The settings, for example the [`LinearSettings`]. A value that does not parse gives the
    /// default settings.
    pub fn read_settings<S: DeserializeOwned + Default>(&self) -> S {
        serde_json::from_value(self.settings.0.clone()).unwrap_or_default()
    }
}
