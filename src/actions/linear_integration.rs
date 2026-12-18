//! The writes of the Linear connection of an organization. An owner or an admin of the
//! organization calls them. Each save checks the key with Linear first, so a key that Linear
//! refuses is never saved.

use laravel::db::Json;
use laravel::model::{create, update};
use laravel::validation::invalid;

use crate::integrations::linear::client::{self, Workspace};
use crate::integrations::linear::tickets::key_error_text;
use crate::models::{LINEAR, LinearConfig, LinearSettings, OrganizationId, OrganizationIntegration, UserId};

/// The text when the default team is not in the teams of the key.
pub const UNKNOWN_TEAM: &str = "Linear has no team with this id for this key. Pick a team from the list.";

/// The text of `last_error` after Linear refused the stored key.
pub const KEY_REFUSED: &str = "Linear refused the key (401).";

/// Connects Linear, or replaces the key of the connection. The default team is the team that the
/// connection had, or the first team by name.
pub async fn connect(
    organization_id: OrganizationId,
    user_id: UserId,
    api_key: &str,
) -> laravel::Result<OrganizationIntegration> {
    let workspace = check_key(api_key).await?;
    let existing = OrganizationIntegration::linear_for(organization_id).await?;
    let kept_team = existing
        .as_ref()
        .and_then(|row| row.linear_settings().default_team_id)
        .filter(|id| workspace.teams.iter().any(|team| &team.id == id));
    let Some(team_id) = kept_team.or_else(|| workspace.teams.first().map(|team| team.id.clone())) else {
        invalid!(api_key => "The Linear workspace has no team. Create a team in Linear first.");
    };
    let config = OrganizationIntegration::encrypt_linear_config(&LinearConfig {
        api_key: api_key.to_owned(),
    })?;
    let settings = settings(&workspace, api_key, team_id);

    match existing {
        Some(mut row) => {
            update!(row {
                config,
                display_name: workspace.name.clone(),
                settings: Json(settings),
                last_error: None::<String>,
            })
            .await?;

            Ok(row)
        }
        None => {
            create!(OrganizationIntegration {
                organization_id,
                provider: LINEAR,
                config,
                display_name: workspace.name.clone(),
                settings: Json(settings),
                created_by_user_id: Some(user_id),
            })
            .await
        }
    }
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
        None => match row.read_linear_config() {
            Ok(config) => config.api_key,
            Err(_) => invalid!(api_key => "Mothtrap cannot read the stored key. Paste the key again."),
        },
    };
    let workspace = match client::workspace(&api_key).await {
        Ok(workspace) => workspace,
        Err(error) => {
            if new_key.is_none() && error == client::LinearError::Unauthorized {
                mark_refused(&mut row).await?;
            }

            invalid!(api_key => key_error_text(&error));
        }
    };

    if !workspace.teams.iter().any(|team| team.id == team_id) {
        invalid!(default_team_id => UNKNOWN_TEAM);
    }

    let config = OrganizationIntegration::encrypt_linear_config(&LinearConfig {
        api_key: api_key.clone(),
    })?;
    let settings = settings(&workspace, &api_key, team_id.to_owned());

    update!(row {
        config,
        display_name: workspace.name.clone(),
        settings: Json(settings),
        last_error: None::<String>,
    })
    .await?;

    Ok(row)
}

/// Removes the connection. The tickets stay, in Mothtrap and in Linear.
pub async fn remove(row: &OrganizationIntegration) -> laravel::Result<()> {
    OrganizationIntegration::query()
        .filter(OrganizationIntegration::id.eq(row.id))
        .delete()
        .await?;

    Ok(())
}

/// Records that Linear refused the stored key. Members then see no Linear item, and admins see
/// "Reconnect Linear".
pub async fn mark_refused(row: &mut OrganizationIntegration) -> laravel::Result<()> {
    update!(row {
        last_error: Some(KEY_REFUSED.to_owned()),
    })
    .await
}

async fn check_key(api_key: &str) -> laravel::Result<Workspace> {
    match client::workspace(api_key).await {
        Ok(workspace) => Ok(workspace),
        Err(error) => invalid!(api_key => key_error_text(&error)),
    }
}

fn settings(workspace: &Workspace, api_key: &str, team_id: String) -> serde_json::Value {
    let last4: String = {
        let chars: Vec<char> = api_key.chars().collect();
        chars[chars.len().saturating_sub(4)..].iter().collect()
    };
    let settings = LinearSettings {
        url_key: workspace.url_key.clone(),
        viewer_name: workspace.viewer_name.clone(),
        key_last4: last4,
        default_team_id: Some(team_id),
        teams: workspace.teams.clone(),
    };

    serde_json::to_value(settings).unwrap_or_default()
}
