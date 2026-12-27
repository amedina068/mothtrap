//! The events of the discarded groups. A person deleted the issue and chose to discard its next events
//! (`actions::issues::delete`). The ingest counts each one on its group and stores nothing.
//!
//! The check runs only for an event that matches no issue, so an event of an existing issue costs no
//! more. The delete frees the hashes of the issue and adds the group in one transaction. So a batch that
//! does not find the issue any more always finds the group.

use std::collections::BTreeMap;

use ingest_core::grouping::{Old, Version};
use laravel::db::Transaction;

use super::old_issues::BROWSER;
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
    let mut group = group_by_hashes(tx, pg, event).await?;
    if group.is_none()
        && let Some(old) = &event.old
    {
        group = take_old_group(tx, pg, event, old).await?;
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

async fn group_by_hashes(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<i64>> {
    let hashes = [
        (
            "SELECT id FROM discarded_groups WHERE project_id = ? AND fingerprint = ?",
            Some(event.fingerprint.as_str()),
        ),
        (
            "SELECT id FROM discarded_groups WHERE project_id = ? AND secondary_hash = ? ORDER BY id LIMIT 1",
            event.secondary_hash.as_deref(),
        ),
    ];
    for (query, hash) in hashes {
        let Some(hash) = hash else { continue };
        let group = q(tx, pg, query)
            .bind(event.project_id)
            .bind(hash)
            .scalar::<i64>()
            .await?;
        if group.is_some() {
            return Ok(group);
        }
    }

    Ok(None)
}

/// Finds a group that the owner discarded before a change of the grouping rules, and gives it the
/// hashes of the event, as `old_issues::adopt` does for an issue.
async fn take_old_group(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    old: &Old,
) -> laravel::Result<Option<i64>> {
    let (fingerprint, secondary_hash) = old.hashes();
    let hashes = [
        (
            "SELECT id, platform FROM discarded_groups WHERE project_id = ? AND fingerprint = ? AND grouping_version < ?",
            Some(fingerprint),
        ),
        (
            "SELECT id, platform FROM discarded_groups WHERE project_id = ? AND secondary_hash = ? AND grouping_version < ? \
             ORDER BY id LIMIT 1",
            secondary_hash,
        ),
    ];
    for (query, hash) in hashes {
        let Some(hash) = hash else { continue };
        let group = q(tx, pg, query)
            .bind(event.project_id)
            .bind(hash.as_str())
            .bind(Version::CURRENT.number())
            .select_one()
            .await?;
        let Some(row) = group else { continue };
        let (group, platform): (i64, Option<String>) = (row.try_get(0)?, row.try_get(1)?);
        // A visitor can read the browser key, so such an event only counts on a group of the server.
        if event.browser && platform.as_deref() != Some(BROWSER) {
            return Ok(Some(group));
        }
        // On Postgres, another writer can give the hash to a group first. The event then counts on the
        // group that this batch found, and the next event finds the other one.
        q(
            tx,
            pg,
            "UPDATE discarded_groups SET fingerprint = ?, secondary_hash = ?, grouping_version = ? \
             WHERE id = ? AND grouping_version < ? AND NOT EXISTS \
             (SELECT 1 FROM discarded_groups AS other WHERE other.project_id = ? AND other.fingerprint = ?)",
        )
        .bind(event.fingerprint.as_str())
        .bind(event.secondary_hash.as_deref())
        .bind(Version::CURRENT.number())
        .bind(group)
        .bind(Version::CURRENT.number())
        .bind(event.project_id)
        .bind(event.fingerprint.as_str())
        .update()
        .await?;
        return Ok(Some(group));
    }

    Ok(None)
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
