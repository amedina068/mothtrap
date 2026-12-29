//! The writes of the Linear connection of an organization. An owner or an admin of the
//! organization calls them. Each save checks the key with Linear first, so a key that Linear
//! refuses is never saved.

use laravel::validation::invalid;

use crate::actions::tracker_connection::{self, Connection, last4};
use crate::integrations::linear::client::{self, LinearError, Workspace};
use crate::integrations::linear::tickets::key_error_text;
use crate::models::{LinearConfig, LinearSettings, OrganizationId, OrganizationIntegration, TicketProvider, UserId};

/// The text when the default team is not in the teams of the key.
pub const UNKNOWN_TEAM: &str = "Linear has no team with this id for this key. Pick a team from the list.";

/// Connects Linear, or replaces the key of the connection. The default team is the team that the
/// connection had, or the first team by name.
pub async fn connect(
    organization_id: OrganizationId,
    user_id: UserId,
    api_key: &str,
) -> laravel::Result<OrganizationIntegration> {
    let workspace = check_key(api_key).await?;
    let existing = OrganizationIntegration::for_provider(organization_id, TicketProvider::Linear).await?;
    let kept_team = existing
        .as_ref()
        .and_then(|row| row.read_settings::<LinearSettings>().default_team_id)
        .filter(|id| workspace.teams.iter().any(|team| &team.id == id));
    let Some(team_id) = kept_team.or_else(|| workspace.teams.first().map(|team| team.id.clone())) else {
        invalid!(api_key => "The Linear workspace has no team. Create a team in Linear first.");
    };
    let connection = connection(&workspace, api_key, team_id)?;

    tracker_connection::save(existing, organization_id, user_id, TicketProvider::Linear, connection).await
}

/// Saves the default team. An empty key keeps the stored key. Mothtrap checks the key with Linear
/// again, so the list of teams is fresh and a stale `last_error` goes away.
pub async fn update(
    mut row: OrganizationIntegration,
    new_key: Option<&str>,
    team_id: &str,
) -> laravel::Result<OrganizationIntegration> {
    let api_key = match new_key {
        Some(key) => key.to_owned(),
        None => match row.read_config::<LinearConfig>() {
            Ok(config) => config.api_key,
            Err(_) => invalid!(api_key => "Mothtrap cannot read the stored key. Paste the key again."),
        },
    };
    let workspace = match client::workspace(&api_key).await {
        Ok(workspace) => workspace,
        Err(error) => {
            if new_key.is_none() && error == LinearError::Unauthorized {
                tracker_connection::mark_refused(&mut row, TicketProvider::Linear).await?;
            }

            invalid!(api_key => key_error_text(&error));
        }
    };

    if !workspace.teams.iter().any(|team| team.id == team_id) {
        invalid!(default_team_id => UNKNOWN_TEAM);
    }

    tracker_connection::replace(row, connection(&workspace, &api_key, team_id.to_owned())?).await
}

async fn check_key(api_key: &str) -> laravel::Result<Workspace> {
    match client::workspace(api_key).await {
        Ok(workspace) => Ok(workspace),
        Err(error) => invalid!(api_key => key_error_text(&error)),
    }
}

fn connection(workspace: &Workspace, api_key: &str, team_id: String) -> laravel::Result<Connection> {
    let settings = LinearSettings {
        url_key: workspace.url_key.clone(),
        viewer_name: workspace.viewer_name.clone(),
        key_last4: last4(api_key),
        default_team_id: Some(team_id),
        teams: workspace.teams.clone(),
    };

    Ok(Connection {
        config: OrganizationIntegration::encrypt_config(&LinearConfig {
            api_key: api_key.to_owned(),
        })?,
        display_name: workspace.name.clone(),
        settings: serde_json::to_value(settings).unwrap_or_default(),
    })
}
