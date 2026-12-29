//! The Jira connection of the organization. An owner or an admin of the organization saves or removes
//! the site with the email and the API token of an Atlassian account, and picks the project and the
//! type of new issues. The email and the token never go back to the page.
//!
//! - `POST /integrations/jira` checks the token with Jira and saves it.
//! - `PATCH /integrations/jira` saves the project and the type. An empty token keeps the stored token.
//! - `DELETE /integrations/jira` removes the connection. The tickets stay.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{jira_integration, tracker_connection};
use crate::http::access::OrganizationManager;
use crate::http::{header_secret, toast_success};
use crate::integrations::jira::tickets::parse_site;
use crate::models::{JiraConfig, OrganizationIntegration, TicketProvider, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewJiraConnection {
    #[validate(required, max_length(255))]
    pub site: String,
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required, max_length(1000))]
    pub api_token: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct JiraSettingsForm {
    #[validate(max_length(1000))]
    pub api_token: Option<String>,
    #[validate(required, max_length(100))]
    pub project_id: String,
    /// Empty for the default type of the project.
    #[validate(max_length(100))]
    pub issue_type_id: Option<String>,
}

/// `POST /integrations/jira`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    manager: OrganizationManager,
    Valid(form): Valid<NewJiraConnection>,
) -> laravel::Result<Redirect> {
    let Some(site) = parse_site(&form.site) else {
        invalid!(site => "Type the address of a Jira Cloud site, for example acme.atlassian.net.");
    };
    let Some(api_token) = clean_token(Some(&form.api_token))? else {
        invalid!(api_token => "Paste the Atlassian API token.");
    };
    let config = JiraConfig {
        site,
        email: form.email.trim().to_owned(),
        api_token,
    };
    let row = jira_integration::connect(manager.organization.id, user.id, config).await?;

    toast_success(format!("Jira site {} connected.", row.display_name))?;

    Ok(Redirect::back())
}

/// `PATCH /integrations/jira`.
pub async fn update(manager: OrganizationManager, Valid(form): Valid<JiraSettingsForm>) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Jira)
        .await?
        .or_abort(404)?;
    let api_token = clean_token(form.api_token.as_deref())?;
    let issue_type_id = form.issue_type_id.as_deref().map(str::trim).filter(|id| !id.is_empty());

    jira_integration::update(row, api_token, form.project_id.trim(), issue_type_id).await?;
    toast_success("Jira settings saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /integrations/jira`.
pub async fn destroy(manager: OrganizationManager) -> laravel::Result<Redirect> {
    let row = OrganizationIntegration::for_provider(manager.organization.id, TicketProvider::Jira)
        .await?
        .or_abort(404)?;

    tracker_connection::remove(&row).await?;
    toast_success("Jira disconnected. The issues stay in Jira.")?;

    Ok(Redirect::back())
}

/// Atlassian says that the length of a token can change, so the form permits a long one.
fn clean_token(text: Option<&str>) -> laravel::Result<Option<String>> {
    match header_secret(text) {
        Ok(token) => Ok(token),
        Err(_) => {
            invalid!(api_token => "The Atlassian API token can have letters, numbers and symbols only, with no space.")
        }
    }
}
