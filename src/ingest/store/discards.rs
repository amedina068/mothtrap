//! The events of the discarded groups. A person deleted the issue and chose to discard its next events
//! (`actions::issues::delete`). The ingest counts each one on its group and stores nothing.
//!
//! The check runs only for an event that matches no issue, so an event of an existing issue costs no
//! more. The delete frees the hashes of the issue and adds the group in one transaction. So a batch that
//! does not find the issue any more always finds the group.

use std::collections::BTreeMap;

use laravel::db::Transaction;

use super::{BatchState, NewEvent, q};

/// Counts the event on its discarded group, and returns true. Returns false when no group matches.
/// The fingerprint wins over the secondary hash, as for the issues.
pub(super) async fn discard(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    count: i64,
    state: &mut BatchState<'_>,
) -> laravel::Result<bool> {
    let mut group = q(
        tx,
        pg,
        "SELECT id FROM discarded_groups WHERE project_id = ? AND fingerprint = ?",
    )
    .bind(event.project_id)
    .bind(event.fingerprint.as_str())
    .scalar::<i64>()
    .await?;
    if group.is_none()
        && let Some(secondary) = event.secondary_hash.as_deref()
    {
        group = q(
            tx,
            pg,
            "SELECT id FROM discarded_groups WHERE project_id = ? AND secondary_hash = ? ORDER BY id LIMIT 1",
        )
        .bind(event.project_id)
        .bind(secondary)
        .scalar::<i64>()
        .await?;
    }
    let Some(group) = group else {
        return Ok(false);
    };

    let (events, last) = state.discarded.entry(group).or_default();
    *events += count;
    if *last < event.received_at {
        last.clone_from(&event.received_at);
    }
    state.result.discarded += usize::try_from(count).unwrap_or(usize::MAX);

    Ok(true)
}

/// Adds the counts of the batch: one UPDATE for each group.
pub(super) async fn write_counts(
    tx: &mut Transaction<'_>,
    pg: bool,
    discarded: &BTreeMap<i64, (i64, String)>,
) -> laravel::Result<()> {
    for (group, (events, last)) in discarded {
        q(
            tx,
            pg,
            "UPDATE discarded_groups SET events = events + ?, last_event_at = \
             CASE WHEN last_event_at IS NULL OR last_event_at < ?ts THEN ?ts ELSE last_event_at END WHERE id = ?",
        )
        .bind(*events)
        .bind(last.as_str())
        .bind(last.as_str())
        .bind(*group)
        .update()
        .await?;
    }

    Ok(())
}
