//! The writes that each tracker connection of an organization shares: save, remove, and the record
//! of a key that the tracker refused. `linear_integration`, `shortcut_integration` and
//! `jira_integration` check the key with the tracker before they save.

use laravel::db::Json;
use laravel::model::{create, update};
use serde_json::Value;

use crate::models::{OrganizationId, OrganizationIntegration, TicketProvider, UserId};

/// A checked connection. `config` is the encrypted text.
pub struct Connection {
    pub config: String,
    pub display_name: String,
    pub settings: Value,
}

/// Saves a new connection of the organization, or replaces the one that it has.
pub async fn save(
    existing: Option<OrganizationIntegration>,
    organization_id: OrganizationId,
    user_id: UserId,
    provider: TicketProvider,
    connection: Connection,
) -> laravel::Result<OrganizationIntegration> {
    if let Some(row) = existing {
        return replace(row, connection).await;
    }

    create!(OrganizationIntegration {
        organization_id,
        provider: provider.as_str(),
        config: connection.config,
        display_name: connection.display_name,
        settings: Json(connection.settings),
        created_by_user_id: Some(user_id),
    })
    .await
}

/// Replaces the key and the settings. The tracker accepted the key, so `last_error` goes away.
pub async fn replace(
    mut row: OrganizationIntegration,
    connection: Connection,
) -> laravel::Result<OrganizationIntegration> {
    update!(row {
        config: connection.config,
        display_name: connection.display_name,
        settings: Json(connection.settings),
        last_error: None::<String>,
    })
    .await?;

    Ok(row)
}

/// Removes the connection. The tickets stay, in Mothtrap and in the tracker.
pub async fn remove(row: &OrganizationIntegration) -> laravel::Result<()> {
    OrganizationIntegration::query()
        .filter(OrganizationIntegration::id.eq(row.id))
        .delete()
        .await?;

    Ok(())
}

/// Records that the tracker refused the stored key. Members then see no item of the tracker, and
/// admins see "Reconnect" with the name of the tracker.
pub async fn mark_refused(row: &mut OrganizationIntegration, provider: TicketProvider) -> laravel::Result<()> {
    update!(row {
        last_error: Some(format!(
            "{} refused the {} (401).",
            provider.name(),
            provider.secret_noun()
        )),
    })
    .await
}

/// The last 4 characters of a key. The page shows them, so an admin knows which key it is.
pub fn last4(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();

    chars[chars.len().saturating_sub(4)..].iter().collect()
}
