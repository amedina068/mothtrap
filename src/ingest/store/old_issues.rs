//! The issues with a hash of the old grouping rules.
//!
//! A change of the rules changes the hashes, but the owner must not see it: the next event of an old
//! error must go to its old issue. So the ingest finds the old issue by the old hash, and the issue
//! takes the hash of today. It keeps its id, and thus its status, mute, notes, assignee and counts.
//!
//! An inline script had one issue for each page before version 3. The first event takes the issue of its
//! page, and the events of the other pages then go to this issue by its new hash. When a person discards
//! this issue, its group has the new hash, so it is for all the pages: the old issue of another page gets
//! no event. The group of an issue of one page is only for this page (`discards`).
//!
//! The second hash has the frames that are not of the app. So it can find the issue of a file for an event
//! of an inline script. Such an event counts on the issue, and the issue keeps its hashes.
//!
//! The first event takes the issue. An old issue can have two causes. Then the event of the second
//! cause finds no old issue, and it makes a new one. So the issue also takes the title and the culprit
//! of the first event: else it can have the title of the other cause.
//!
//! The old rules are less exact than the rules of today, and each visitor of a web page can read a
//! browser key. So an event of a browser key can take only an issue of a browser: else a visitor can
//! give an issue of the server another hash, and its mute no longer has an effect. On an old issue of
//! the server, such an event counts and can open a resolved issue again, as it did before the upgrade.
//! It makes no new issue, because a visitor can also copy the exact hash, and then the next server event
//! goes to the new issue.
//!
//! A visitor can take some old issues of a browser: the visitor sends an event with the old hash, and the
//! issue then takes the hash of that event. This applies to each issue of version 1. It also applies to
//! an issue of version 2 when the place of its frame has no extension of a script, for example `gtag/js`.
//! The visitor also writes the URL of the page, so an inline frame can have the same place. The next event
//! of the real error then makes a new issue, and a visitor can take this one too. A discard holds, because
//! a group of version 2 keeps its hashes. The title and the culprit stay, because a visitor can write a
//! text there that the owner reads and trusts.
//!
//! The issue knows the platform and not the key. An issue that a server key made with the platform
//! `javascript` stays open to this. The SDKs send `javascript` only from a browser: a Node server sends
//! `node`.

use ingest_core::grouping::{INLINE_SCRIPT, Version};
use laravel::db::{DatabaseError, Transaction};

use super::{IssueState, NewEvent, WriteError, backend, connection, discards, issue_by_hashes, issue_state, q, sql};

/// The platform of the events of a browser.
pub(super) const BROWSER: &str = "javascript";

/// The query for an old issue by its fingerprint.
pub const OLD_ISSUE_BY_FINGERPRINT: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release, level, \
     mute_condition, mute_target, mute_baseline, mute_usual, muted_at, times_seen, platform \
     FROM issues WHERE project_id = ? AND fingerprint = ? AND grouping_version < ?";

/// The query for an old issue by its secondary hash, as the old server found it.
pub const OLD_ISSUE_BY_SECONDARY_HASH: &str = "SELECT id, status, resolved_in_release, resolved_in_next_release, level, \
     mute_condition, mute_target, mute_baseline, mute_usual, muted_at, times_seen, platform \
     FROM issues WHERE project_id = ? AND secondary_hash = ? AND grouping_version < ? ORDER BY id LIMIT 1";

/// True when the project has an issue or a discarded group with a hash of version 1. An event of
/// version 3 does not ask, because almost each project has an issue of version 2.
///
/// # Errors
///
/// Returns the database error with its class.
pub async fn has_old_issues(project_id: i64) -> Result<bool, WriteError> {
    let result = async {
        let (connection, pg) = connection()?;
        let row = connection
            .query(sql::query(
                "SELECT 1 WHERE EXISTS (SELECT 1 FROM issues WHERE project_id = ? AND grouping_version < ?) \
                 OR EXISTS (SELECT 1 FROM discarded_groups WHERE project_id = ? AND grouping_version < ?)",
                pg,
            ))
            .bind(project_id)
            .bind(Version::CURRENT.number())
            .bind(project_id)
            .bind(Version::CURRENT.number())
            .select_one()
            .await?;
        Ok(row.is_some())
    }
    .await;
    result.map_err(|error| WriteError::classify(backend(), error))
}

/// Finds the old issue of the event and gives it the hashes, the title and the culprit of the event.
/// Returns `None` when no old issue matches. An event of a visitor does not change an issue of the server,
/// and it never writes a text of its own into a title or a culprit.
pub(super) async fn adopt(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<IssueState>> {
    let Some(Found { issue, platform, takes }) = find(tx, pg, event).await? else {
        return Ok(None);
    };
    // A person discarded the inline script on all the pages.
    if event.version_2.is_some() && discards::group_by_hashes(tx, pg, event).await?.is_some() {
        return Ok(None);
    }
    if event.browser && platform.as_deref() != Some(BROWSER) {
        return Ok(Some(issue));
    }
    if !takes {
        return Ok(Some(issue));
    }
    let culprit = event.culprit.as_deref();
    // The savepoint keeps the batch when Postgres refuses the hash.
    let mut savepoint = tx.begin().await?;
    let taken = q(
        &mut savepoint,
        pg,
        "UPDATE issues SET fingerprint = ?, secondary_hash = ?, grouping_version = ?, \
         title = COALESCE(CAST(? AS VARCHAR), title), culprit = COALESCE(CAST(? AS VARCHAR), culprit) \
         WHERE id = ? AND grouping_version < ?",
    )
    .bind(event.fingerprint.as_str())
    .bind(event.secondary_hash.as_deref())
    .bind(event.version().number())
    .bind((!event.browser).then_some(event.title.as_str()))
    // The culprit of an inline script is a text of the server. The old one is the path of one page.
    .bind(culprit.filter(|culprit| !event.browser || *culprit == INLINE_SCRIPT))
    .bind(issue.id)
    .bind(event.version().number())
    .update()
    .await;
    match taken {
        Ok(1..) => {
            savepoint.commit().await?;
            Ok(Some(issue))
        }
        // On Postgres, another writer was first: it gave the hash to this issue or to another one.
        Ok(0) => {
            savepoint.commit().await?;
            issue_by_hashes(tx, pg, event).await
        }
        Err(error) if is_conflict(&error) => {
            savepoint.rollback().await?;
            issue_by_hashes(tx, pg, event).await
        }
        Err(error) => Err(error),
    }
}

struct Found {
    issue: IssueState,
    platform: Option<String>,
    /// True when the issue can take the hashes of the event.
    takes: bool,
}

/// The old issue of the event.
async fn find(tx: &mut Transaction<'_>, pg: bool, event: &NewEvent) -> laravel::Result<Option<Found>> {
    let hashes = event.old_hashes().flat_map(|(fingerprint, secondary_hash)| {
        [
            (OLD_ISSUE_BY_FINGERPRINT, Some(fingerprint), true),
            (
                OLD_ISSUE_BY_SECONDARY_HASH,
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
        if let Some(row) = row {
            return Ok(Some(Found {
                issue: issue_state(&row)?,
                platform: row.try_get(11)?,
                takes,
            }));
        }
    }
    Ok(None)
}

/// True when another issue of the project has the hash (the unique index of Postgres).
fn is_conflict(error: &laravel::Error) -> bool {
    const UNIQUE_VIOLATION: &str = "23505";
    matches!(
        error.downcast_ref::<DatabaseError>(),
        Some(DatabaseError::Database(server)) if server.code.as_deref() == Some(UNIQUE_VIOLATION)
    )
}
