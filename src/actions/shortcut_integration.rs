//! The writes of the Shortcut connection of an organization. An owner or an admin of the
//! organization calls them. Each save checks the token with Shortcut first, so a token that
//! Shortcut refuses is never saved.

use laravel::validation::invalid;

use crate::actions::tracker_connection::{self, Connection, last4};
use crate::integrations::shortcut::client::{self, ShortcutError, Workspace};
use crate::integrations::shortcut::tickets::token_error_text;
use crate::models::{
    OrganizationId, OrganizationIntegration, ShortcutConfig, ShortcutSettings, TicketProvider, UserId,
};

/// The text when the default team is not in the teams of the workspace.
pub const UNKNOWN_TEAM: &str = "Shortcut has no team with this id for this token. Pick a team from the list.";

/// Connects Shortcut, or replaces the token of the connection. The team is the team that the
/// connection had, or the only team of the workspace. With more teams, a new story has no team
/// until an admin picks one.
pub async fn connect(
    organization_id: OrganizationId,
    user_id: UserId,
    api_token: &str,
) -> laravel::Result<OrganizationIntegration> {
    let workspace = match client::workspace(api_token).await {
        Ok(workspace) => workspace,
        Err(error) => invalid!(api_token => token_error_text(error)),
    };
    let existing = OrganizationIntegration::for_provider(organization_id, TicketProvider::Shortcut).await?;
    let kept_team = existing
        .as_ref()
        .and_then(|row| row.read_settings::<ShortcutSettings>().default_team_id)
        .filter(|id| has_team(&workspace, id));
    let team_id = kept_team.or_else(|| match workspace.teams.as_slice() {
        [team] => Some(team.id.clone()),
        _ => None,
    });
    let connection = connection(workspace, api_token, team_id)?;

    tracker_connection::save(existing, organization_id, user_id, TicketProvider::Shortcut, connection).await
}

/// Saves the team of new stories. `None` gives stories with no team. An empty token keeps the stored
/// token. Mothtrap checks the token with Shortcut again, so the teams and their workflows are fresh
/// and a stale `last_error` goes away.
pub async fn update(
    mut row: OrganizationIntegration,
    new_token: Option<&str>,
    team_id: Option<&str>,
) -> laravel::Result<OrganizationIntegration> {
    let api_token = match new_token {
        Some(token) => token.to_owned(),
        None => match row.read_config::<ShortcutConfig>() {
            Ok(config) => config.api_token,
            Err(_) => invalid!(api_token => "Mothtrap cannot read the stored token. Paste the token again."),
        },
    };
    let workspace = match client::workspace(&api_token).await {
        Ok(workspace) => workspace,
        Err(error) => {
            if new_token.is_none() && error == ShortcutError::Unauthorized {
                tracker_connection::mark_refused(&mut row, TicketProvider::Shortcut).await?;
            }

            invalid!(api_token => token_error_text(error));
        }
    };

    if team_id.is_some_and(|id| !has_team(&workspace, id)) {
        invalid!(default_team_id => UNKNOWN_TEAM);
    }

    let connection = connection(workspace, &api_token, team_id.map(str::to_owned))?;

    tracker_connection::replace(row, connection).await
}

fn has_team(workspace: &Workspace, id: &str) -> bool {
    workspace.teams.iter().any(|team| team.id == id)
}

fn connection(workspace: Workspace, api_token: &str, team_id: Option<String>) -> laravel::Result<Connection> {
    let settings = ShortcutSettings {
        url_slug: workspace.url_slug,
        member_name: workspace.member_name,
        token_last4: last4(api_token),
        default_team_id: team_id,
        workflow_state_id: workspace.workflow_state_id,
        teams: workspace.teams,
    };

    Ok(Connection {
        config: OrganizationIntegration::encrypt_config(&ShortcutConfig {
            api_token: api_token.to_owned(),
        })?,
        display_name: workspace.name,
        settings: serde_json::to_value(settings).unwrap_or_default(),
    })
}
