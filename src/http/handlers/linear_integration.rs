//! The Linear connection of the organization (`.council/github-integration/PLAN.md`, section
//! 8.4). An owner or an admin of the organization saves or removes the API key and picks the team
//! of new tickets. The key never goes back to the page.
//!
//! - `POST /integrations/linear` checks the key with Linear and saves it.
//! - `PATCH /integrations/linear` saves the default team. An empty key keeps the stored key.
//! - `DELETE /integrations/linear` removes the connection. The tickets stay.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{linear_integration, tracker_connection};
use crate::http::access::OrganizationManager;
use crate::http::{header_secret, toast_success};
use crate::models::{OrganizationIntegration, TicketProvider, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewLinearKey {
    #[validate(required, max_length(255))]
    pub api_key: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct LinearSettingsForm {
    #[validate(max_length(255))]
    pub api_key: Option<String>,
    #[validate(required, max_length(100))]
    pub default_team_id: String,
}

/// `POST /integrations/linear`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    manager: OrganizationManager,
    Valid(form): Valid<NewLinearKey>,
) -> laravel::Result<Redirect> {
    let Some(api_key) = clean_key(Some(&form.api_key))? else {
        invalid!(api_key => "Paste the Linear API key.");
    };
    let row = linear_integration::connect(manager.organization.id, user.id, &api_key).await?;

    toast_success(format!("Linear workspace {} connected.", row.display_name))?;

    Ok(Redirect::back())
}

/// `PATCH /integrations/linear`.
pub async fn update(manager: OrganizationManager, Valid(form): Valid<LinearSettingsForm>) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Linear)
        .await?
        .or_abort(404)?;
    let api_key = clean_key(form.api_key.as_deref())?;

    linear_integration::update(row, api_key.as_deref(), form.default_team_id.trim()).await?;
    toast_success("Linear settings saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /integrations/linear`.
pub async fn destroy(manager: OrganizationManager) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Linear)
        .await?
        .or_abort(404)?;

    tracker_connection::remove(&row).await?;
    toast_success("Linear disconnected. The tickets stay in Linear.")?;

    Ok(Redirect::back())
}

fn clean_key(text: Option<&str>) -> laravel::Result<Option<String>> {
    match header_secret(text) {
        Ok(key) => Ok(key),
        Err(_) => invalid!(api_key => "The Linear API key can have letters, numbers and symbols only, with no space."),
    }
}
