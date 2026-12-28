//! The events of the discarded groups. A person deleted the issue and chose to discard its next events
//! (`actions::issues::delete`). The ingest counts each one on its group and stores nothing.
//!
//! The check runs only for an event that matches no issue, so an event of an existing issue costs no
//! more. Only an event of an inline script is different (see below). The delete frees the hashes of the
//! issue and adds the group in one transaction. So a batch that does not find the issue any more always
//! finds the group.
//!
//! An inline script had one issue for each page before version 3 of the grouping. A group of such an issue
//! is only for its page: it keeps the hashes of version 2 and never takes the hash of all the pages. An
//! event of this page is discarded also when an issue has the hash of all the pages. A group of an issue of
//! version 3 is for all the pages.

use std::collections::BTreeMap;

use ingest_core::grouping::Version;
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
    if group.is_none() {
        group = old_group(tx, pg, event).await?;
    }
    let Some(group) = group else {
        return Ok(false);
    };
    count_on(group, event, count, state);

    Ok(true)
}

/// Counts an event that has an issue on the discarded group of its page, and returns true. Returns false
/// when no group matches. The issue is of another page and has the hash of all the pages. Only an event of
/// an inline script does these reads.
pub(super) async fn discard_page(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
    count: i64,
    state: &mut BatchState<'_>,
) -> laravel::Result<bool> {
    if event.version_2.is_none() {
        return Ok(false);
    }
    let Some(group) = old_group(tx, pg, event).await? else {
        return Ok(false);
    };
    count_on(group, event, count, state);

    Ok(true)
}

fn count_on(group: i64, event: &NewEvent, count: i64, state: &mut BatchState<'_>) {
    let (events, last) = state.discarded.entry(group).or_default();
    *events += count;
    if *last < event.received_at {
        last.clone_from(&event.received_at);
    }
    state.result.discarded += usize::try_from(count).unwrap_or(usize::MAX);
}

/// The discarded group with the hashes of the event.
pub(super) async fn group_by_hashes(
    tx: &mut Transaction<'_>,
    pg: bool,
    event: &NewEvent,
) -> laravel::Result<Option<i64>> {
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

const OLD_GROUP_BY_FINGERPRINT: &str = "SELECT id, platform, grouping_version FROM discarded_groups \
    WHERE project_id = ? AND fingerprint = ? AND grouping_version < ?";

const OLD_GROUP_BY_SECONDARY_HASH: &str = "SELECT id, platform, grouping_version FROM discarded_groups \
    WHERE project_id = ? AND secondary_hash = ? AND grouping_version < ? ORDER BY id LIMIT 1";

/// Finds a group that the owner discarded before a change of the grouping rules. A group of version 1
/// takes the hashes of version 2, as `old_issues::adopt` does for an issue. A group of version 2 is of one
/// page of an inline script, and it keeps its hashes.
async fn old_group(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<i64>> {
    let hashes = event.old_hashes().flat_map(|(fingerprint, secondary_hash)| {
        [
            (OLD_GROUP_BY_FINGERPRINT, Some(fingerprint), true),
            (
                OLD_GROUP_BY_SECONDARY_HASH,
                secondary_hash,
                event.takes_by_secondary_hash(),
            ),
        ]
    });
    for (query, hash, takes) in hashes {
        let Some(hash) = hash else { continue };
        let row = q(tx, pg, query)
            .bind(event.project_id)
            .bind(hash.as_str())
            .bind(event.version().number())
            .select_one()
            .await?;
        let Some(row) = row else { continue };
        let (group, platform): (i64, Option<String>) = (row.try_get(0)?, row.try_get(1)?);
        // A visitor can read the browser key, so such an event only counts on a group of the server.
        let of_the_server = event.browser && platform.as_deref() != Some(BROWSER);
        if takes && !of_the_server && row.try_get::<i16>(2)? < Version::Two.number() {
            take(tx, pg, event, group).await?;
        }
        return Ok(Some(group));
    }

    Ok(None)
}

/// Gives a group of version 1 the hashes of version 2. On Postgres, another writer can give the hash to a
/// group first. The event then counts on the group that this batch found, and the next event finds the
/// other one.
async fn take(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent, group: i64) -> laravel::Result<()> {
    let (fingerprint, secondary_hash) = match &event.version_2 {
        Some((fingerprint, secondary_hash)) => (fingerprint, secondary_hash),
        None => (&event.fingerprint, &event.secondary_hash),
    };
    q(
        tx,
        pg,
        "UPDATE discarded_groups SET fingerprint = ?, secondary_hash = ?, grouping_version = ? \
         WHERE id = ? AND grouping_version < ? AND NOT EXISTS \
         (SELECT 1 FROM discarded_groups AS other WHERE other.project_id = ? AND other.fingerprint = ?)",
    )
    .bind(fingerprint.as_str())
    .bind(secondary_hash.as_deref())
    .bind(Version::Two.number())
    .bind(group)
    .bind(Version::Two.number())
    .bind(event.project_id)
    .bind(fingerprint.as_str())
    .update()
    .await?;

    Ok(())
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
