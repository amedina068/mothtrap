//! Whether Mothtrap can create a ticket in a tracker that the organization connected with a key,
//! and where the ticket goes: Linear and Shortcut. GitHub has its own rules, because it uses an
//! app and the repository of the project (`issue_tickets::GithubTarget`).

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::models::{
    LinearConfig, LinearSettings, LinearTeam, OrganizationId, OrganizationIntegration, ShortcutConfig,
    ShortcutSettings, ShortcutTeam, TicketProvider,
};

/// The state of a tracker for the organization.
pub enum TrackerTarget<T> {
    /// The connection works. `destination` has the key and the place of a new ticket.
    Ready {
        integration: Box<OrganizationIntegration>,
        destination: T,
    },
    /// The tracker is connected, but Mothtrap cannot use it: the tracker refused the key, `APP_KEY`
    /// cannot read it, or the connection has no team. Only an admin can repair it.
    Broken { reason: String },
    /// The organization has no connection to the tracker.
    NotConnected,
}

/// The key and the team of a new Linear issue.
pub struct LinearDestination {
    pub api_key: String,
    pub team: LinearTeam,
}

/// The token, the team and the state of a new Shortcut story.
pub struct ShortcutDestination {
    pub api_token: String,
    pub team: Option<ShortcutTeam>,
    pub workflow_state_id: i64,
}

/// The state of Linear for the organization.
pub async fn linear(organization_id: OrganizationId) -> laravel::Result<TrackerTarget<LinearDestination>> {
    load(organization_id, TicketProvider::Linear, |config: LinearConfig, row| {
        let settings: LinearSettings = row.read_settings();
        let team = settings
            .default_team()
            .cloned()
            .ok_or("Pick a Linear team on the Integrations page.")?;

        Ok(LinearDestination {
            api_key: config.api_key,
            team,
        })
    })
    .await
}

/// The state of Shortcut for the organization.
pub async fn shortcut(organization_id: OrganizationId) -> laravel::Result<TrackerTarget<ShortcutDestination>> {
    load(
        organization_id,
        TicketProvider::Shortcut,
        |config: ShortcutConfig, row| {
            let settings: ShortcutSettings = row.read_settings();
            let team = settings.default_team().cloned();

            Ok(ShortcutDestination {
                api_token: config.api_token,
                workflow_state_id: team
                    .as_ref()
                    .map_or(settings.workflow_state_id, |team| team.workflow_state_id),
                team,
            })
        },
    )
    .await
}

async fn load<C: DeserializeOwned, T>(
    organization_id: OrganizationId,
    provider: TicketProvider,
    destination: impl FnOnce(C, &OrganizationIntegration) -> Result<T, &'static str>,
) -> laravel::Result<TrackerTarget<T>> {
    let Some(row) = OrganizationIntegration::for_provider(organization_id, provider).await? else {
        return Ok(TrackerTarget::NotConnected);
    };
    let (name, noun) = (provider.name(), provider.secret_noun());

    if row.last_error.is_some() {
        return Ok(TrackerTarget::Broken {
            reason: format!("{name} refused the {noun}. Paste a new {noun} on the Integrations page."),
        });
    }

    let Ok(config) = row.read_config() else {
        return Ok(TrackerTarget::Broken {
            reason: format!("Mothtrap cannot read the {name} {noun}. Paste the {noun} again on the Integrations page."),
        });
    };

    Ok(match destination(config, &row) {
        Ok(destination) => TrackerTarget::Ready {
            integration: Box::new(row),
            destination,
        },
        Err(reason) => TrackerTarget::Broken {
            reason: reason.to_owned(),
        },
    })
}

impl<T> TrackerTarget<T> {
    /// The item of the "Ticket" menu. `target` gives the text of the destination. A member cannot
    /// repair a broken connection, so a member sees no item for it.
    pub fn menu_item(
        &self,
        provider: TicketProvider,
        can_connect: bool,
        target: impl FnOnce(&T) -> String,
    ) -> Option<Value> {
        match self {
            Self::Ready { destination, .. } => Some(json!({
                "provider": provider.as_str(),
                "label": provider.label(),
                "target": target(destination),
                "available": true,
                "reason": null,
            })),
            Self::Broken { reason } if can_connect => Some(json!({
                "provider": provider.as_str(),
                "label": format!("Reconnect {}", provider.name()),
                "target": null,
                "available": false,
                "reason": reason,
            })),
            Self::Broken { .. } | Self::NotConnected => None,
        }
    }
}

/// The text of a Linear team in the menu, for example "Engineering (ENG)".
pub fn linear_label(destination: &LinearDestination) -> String {
    format!("{} ({})", destination.team.name, destination.team.key)
}

/// The text of a Shortcut team in the menu, for example "Payments".
pub fn shortcut_label(destination: &ShortcutDestination) -> String {
    destination
        .team
        .as_ref()
        .map_or_else(|| "No team".to_owned(), |team| team.name.clone())
}
