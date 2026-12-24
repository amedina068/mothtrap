//! The write of the lost events (`ingest::losses`).

use std::collections::BTreeMap;

use super::{connection, q};
use crate::ingest::losses::{Key, Loss};
use crate::support::transaction;

/// Adds the counts to `project_event_losses` in one transaction. A project that is gone gets no row,
/// so its counts do not stop the counts of the other projects.
pub async fn write_losses(counts: &BTreeMap<Key, Loss>) -> laravel::Result<()> {
    let (connection, pg) = connection()?;
    connection
        .transaction(async |tx| {
            transaction::take_write_lock(tx).await?;
            for ((project_id, hour, reason), loss) in counts {
                q(
                    tx,
                    pg,
                    "INSERT INTO project_event_losses (project_id, hour, reason, count, last_at) \
                     SELECT id, ?ts, CAST(? AS VARCHAR), CAST(? AS BIGINT), ?ts FROM projects WHERE id = ? \
                     ON CONFLICT (project_id, hour, reason) \
                     DO UPDATE SET count = project_event_losses.count + excluded.count, \
                     last_at = CASE WHEN excluded.last_at > project_event_losses.last_at \
                     THEN excluded.last_at ELSE project_event_losses.last_at END",
                )
                .bind(hour.as_str())
                .bind(reason.as_str())
                .bind(loss.count)
                .bind(loss.last_at.as_str())
                .bind(*project_id)
                .statement()
                .await?;
            }
            Ok(())
        })
        .await
}
