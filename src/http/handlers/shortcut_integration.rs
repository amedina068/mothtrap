//! The Shortcut connection of the organization. An owner or an admin of the organization saves or
//! removes the API token and picks the team of new stories. The token never goes back to the page.
//!
//! - `POST /integrations/shortcut` checks the token with Shortcut and saves it.
//! - `PATCH /integrations/shortcut` saves the team. An empty token keeps the stored token.
//! - `DELETE /integrations/shortcut` removes the connection. The tickets stay.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{shortcut_integration, tracker_connection};
use crate::http::access::OrganizationManager;
use crate::http::{header_secret, toast_success};
use crate::models::{OrganizationIntegration, TicketProvider, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewShortcutToken {
    #[validate(required, max_length(255))]
    pub api_token: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ShortcutSettingsForm {
    #[validate(max_length(255))]
    pub api_token: Option<String>,
    /// Empty for stories with no team.
    #[validate(max_length(100))]
    pub default_team_id: Option<String>,
}

/// `POST /integrations/shortcut`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    manager: OrganizationManager,
    Valid(form): Valid<NewShortcutToken>,
) -> laravel::Result<Redirect> {
    let Some(api_token) = clean_token(Some(&form.api_token))? else {
        invalid!(api_token => "Paste the Shortcut API token.");
    };
    let row = shortcut_integration::connect(manager.organization.id, user.id, &api_token).await?;

    toast_success(format!("Shortcut workspace {} connected.", row.display_name))?;

    Ok(Redirect::back())
}

/// `PATCH /integrations/shortcut`.
pub async fn update(
    manager: OrganizationManager,
    Valid(form): Valid<ShortcutSettingsForm>,
) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Shortcut)
        .await?
        .or_abort(404)?;
    let api_token = clean_token(form.api_token.as_deref())?;
    let team_id = form
        .default_team_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());

    shortcut_integration::update(row, api_token.as_deref(), team_id).await?;
    toast_success("Shortcut settings saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /integrations/shortcut`.
pub async fn destroy(manager: OrganizationManager) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Shortcut)
        .await?
        .or_abort(404)?;

    tracker_connection::remove(&row).await?;
    toast_success("Shortcut disconnected. The stories stay in Shortcut.")?;

    Ok(Redirect::back())
}

fn clean_token(text: Option<&str>) -> laravel::Result<Option<String>> {
    match header_secret(text) {
        Ok(token) => Ok(token),
        Err(_) => {
            invalid!(api_token => "The Shortcut API token can have letters, numbers and symbols only, with no space.")
        }
    }
}
