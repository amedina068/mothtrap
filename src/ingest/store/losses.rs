//! The write of the lost events (`ingest::losses`).

use std::collections::BTreeMap;

use super::{connection, q};
use crate::ingest::losses::Key;
use crate::support::transaction;

/// Adds the counts to `project_event_losses` in one transaction. A project that is gone gets no row,
/// so its counts do not stop the counts of the other projects.
pub async fn write_losses(counts: &BTreeMap<Key, i64>) -> laravel::Result<()> {
    let (connection, pg) = connection()?;
    connection
        .transaction(async |tx| {
            transaction::take_write_lock(tx).await?;
            for ((project_id, hour, reason), count) in counts {
                q(
                    tx,
                    pg,
                    "INSERT INTO project_event_losses (project_id, hour, reason, count) \
                     SELECT id, ?ts, CAST(? AS VARCHAR), CAST(? AS BIGINT) FROM projects WHERE id = ? \
                     ON CONFLICT (project_id, hour, reason) \
                     DO UPDATE SET count = project_event_losses.count + excluded.count",
                )
                .bind(hour.as_str())
                .bind(reason.as_str())
                .bind(*count)
                .bind(*project_id)
                .statement()
                .await?;
            }
            Ok(())
        })
        .await
}
