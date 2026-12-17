//! The reads of the notification channels of an organization.

use std::collections::HashMap;

use laravel::db;

use crate::models::{NotificationChannel, OrganizationId};

/// The channels of the organization, by name.
pub async fn for_organization(organization_id: OrganizationId) -> laravel::Result<Vec<NotificationChannel>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id))
        .order_by(NotificationChannel::name.asc())
        .get()
        .await
}

/// The channel of the organization, or `None` for a channel that does not exist and for a
/// channel of another organization.
pub async fn find_in_organization(
    organization_id: OrganizationId,
    channel_id: i64,
) -> laravel::Result<Option<NotificationChannel>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id) & NotificationChannel::id.eq(channel_id))
        .first()
        .await
}

/// The ids among `ids` of the channels of the organization.
pub async fn ids_in_organization(organization_id: OrganizationId, ids: Vec<i64>) -> laravel::Result<Vec<i64>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization_id) & NotificationChannel::id.is_in(ids))
        .pluck(NotificationChannel::id)
        .await
}

#[derive(db::FromRow)]
struct RuleCount {
    notification_channel_id: i64,
    rules: i64,
}

/// The number of alert rules that send to each channel. A channel with no rule is not in the
/// map.
pub async fn rule_counts(channel_ids: Vec<i64>) -> laravel::Result<HashMap<i64, i64>> {
    if channel_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let counts = db::query!(
        "SELECT notification_channel_id, COUNT(*) AS rules FROM alert_rule_channel \
         WHERE notification_channel_id IN ({...channel_ids}) GROUP BY notification_channel_id"
    )
    .select_as::<RuleCount>()
    .await?;

    Ok(counts
        .into_iter()
        .map(|count| (count.notification_channel_id, count.rules))
        .collect())
}
