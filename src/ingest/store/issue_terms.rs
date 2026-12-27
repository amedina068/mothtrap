//! The table `issue_terms`: the distinct users, paths and tags of each issue. The issue search reads
//! it.
//!
//! A browser key is public, so a person can invent paths. An issue keeps at most `MAX_PATHS` of them.
//! The users and the tags have no limit: a limit would hide the large issues from a search for one
//! customer. Each row needs a stored event, and the retention removes it.
//!
//! In most batches the table has each value already. The worker remembers these values, so they add no
//! query. The rows go in at the end of the batch, in the order of the primary key, so two processes on
//! Postgres do not lock each other.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use ingest_core::search::{self, UserValues};
use laravel::db::{self, Driver, Transaction};
use serde_json::Value;

use super::issue_clients::KnownNames;
use super::{NewEvent, q};
use crate::support::{event_payload, transaction};

/// The most paths of an issue. The event keeps a path over the limit, but the search does not find it.
pub const MAX_PATHS: i64 = 100;

/// The kind of the id, the username and the email of a user.
pub const USER: &str = "user";

/// The kind of the path of the request.
pub const PATH: &str = "path";

/// The kind of a tag: this prefix and the key. Only SQLite has these rows, because the tag filter
/// of Postgres reads `event_tags`.
pub const TAG_PREFIX: &str = "t:";

/// The most values of one lookup or one insert. Each one has 5 parameters, so a statement has at most
/// 500: below the limit of old SQLite builds (999).
const ROWS: usize = 100;

/// The users and the path of an event.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchValues {
    pub users: UserValues,
    pub path: Option<String>,
}

/// The issue, the kind and the value.
type Name<'a> = (i64, Cow<'a, str>, &'a str);

/// The values of a batch, each with its project and the day of its newest event.
#[derive(Default)]
pub(super) struct IssueTerms<'a>(BTreeMap<Name<'a>, (i64, String)>);

impl<'a> IssueTerms<'a> {
    /// Takes the users, the path and the tags of a stored event.
    pub(super) fn add(&mut self, project_id: i64, issue_id: i64, event: &'a NewEvent) {
        let day = event.received_day();
        self.add_values((project_id, issue_id), &day, &event.search, &event.tags);
    }

    fn add_values(
        &mut self,
        (project_id, issue_id): (i64, i64),
        day: &str,
        search: &'a SearchValues,
        tags: &'a [(String, String)],
    ) {
        let users = &search.users;

        for value in users.key.iter().chain(&users.others) {
            self.put((issue_id, USER.into(), value), project_id, day);
        }

        if let Some(path) = &search.path {
            self.put((issue_id, PATH.into(), path), project_id, day);
        }

        for (key, value) in tags {
            if !value.is_empty() {
                self.put((issue_id, format!("{TAG_PREFIX}{key}").into(), value), project_id, day);
            }
        }
    }

    fn put(&mut self, name: Name<'a>, project_id: i64, day: &str) {
        let (_, newest) = self.0.entry(name).or_insert_with(|| (project_id, day.to_owned()));

        if newest.as_str() < day {
            day.clone_into(newest);
        }
    }

    /// True when the issue did not have the user `value` before this event. It reads this batch, the
    /// memory of the worker and the table, and writes nothing: `add` takes the value.
    pub(super) async fn is_new_user(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        known: &KnownNames,
        issue_id: i64,
        value: &str,
        day: &str,
    ) -> laravel::Result<bool> {
        let name: Name<'_> = (issue_id, USER.into(), value);

        if self.0.contains_key(&name) || known.has(hash(&name, day)) {
            return Ok(false);
        }

        let row = q(
            tx,
            pg,
            "SELECT 1 FROM issue_terms WHERE issue_id = ? AND kind = ? AND value = ?",
        )
        .bind(issue_id)
        .bind(USER)
        .bind(value)
        .select_one()
        .await?;

        Ok(row.is_none())
    }

    /// Writes the values that the table does not have, and the newer days. `known` has the values of
    /// the batches before this one, and `written` gets the values of this batch.
    pub(super) async fn write(
        &self,
        tx: &mut Transaction<'_>,
        pg: bool,
        known: &KnownNames,
        written: &mut KnownNames,
    ) -> laravel::Result<()> {
        let rows: Vec<_> = self
            .0
            .iter()
            .filter(|((_, kind, _), _)| !(pg && kind.starts_with(TAG_PREFIX)))
            .filter(|(name, (_, day))| {
                let hash = hash(name, day);
                !known.has(hash) && written.insert(hash)
            })
            .collect();
        let mut paths: HashMap<i64, i64> = HashMap::new();
        let mut write = Vec::new();

        for chunk in rows.chunks(ROWS) {
            for (index, is_new) in lookup(tx, pg, chunk).await? {
                let Some(&(name, value)) = chunk.get(index) else {
                    continue;
                };

                if is_new && name.1 == PATH {
                    let count = match paths.get(&name.0) {
                        Some(count) => *count,
                        None => path_count(tx, pg, name.0).await?,
                    };
                    let is_full = count >= MAX_PATHS;
                    paths.insert(name.0, count + i64::from(!is_full));

                    if is_full {
                        continue;
                    }
                }

                write.push((name, value));
            }
        }

        for chunk in write.chunks(ROWS) {
            let mut insert = q(tx, pg, INSERTS[chunk.len() - 1]);

            for ((issue_id, kind, value), (project_id, day)) in chunk {
                insert = insert
                    .bind(*project_id)
                    .bind(*issue_id)
                    .bind(kind.as_ref())
                    .bind(*value)
                    .bind(day.as_str());
            }

            insert.statement().await?;
        }

        Ok(())
    }
}

/// The name of a value in the memory of the worker, with the day.
fn hash(name: &Name<'_>, day: &str) -> u64 {
    KnownNames::hash(("issue_terms", name, day))
}

type Row<'r, 'a> = (&'r Name<'a>, &'r (i64, String));

/// The rows of `chunk` that need a write: the index, and true when the table does not have the value.
async fn lookup(tx: &mut Transaction<'_>, pg: bool, chunk: &[Row<'_, '_>]) -> laravel::Result<Vec<(usize, bool)>> {
    let mut query = q(tx, pg, LOOKUPS[chunk.len() - 1]);

    for (index, ((issue_id, kind, value), (_, day))) in chunk.iter().enumerate() {
        query = query
            .bind(index as i64)
            .bind(*issue_id)
            .bind(kind.as_ref())
            .bind(*value)
            .bind(day.as_str());
    }

    query
        .select()
        .await?
        .iter()
        .map(|row| {
            let index: i64 = row.try_get(0)?;
            let known: Option<i64> = row.try_get(1)?;
            Ok((usize::try_from(index).unwrap_or(usize::MAX), known.is_none()))
        })
        .collect()
}

async fn path_count(tx: &mut Transaction<'_>, pg: bool, issue_id: i64) -> laravel::Result<i64> {
    let count = q(
        tx,
        pg,
        "SELECT COUNT(*) FROM issue_terms WHERE issue_id = ? AND kind = ?",
    )
    .bind(issue_id)
    .bind(PATH)
    .scalar::<i64>()
    .await?;

    Ok(count.unwrap_or(0))
}

/// The lookup of 1 to `ROWS` values. Each one is a probe of the primary key.
static LOOKUPS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    (1..=ROWS)
        .map(|rows| {
            let values = vec!["(?, ?, ?, ?, ?ts)"; rows].join(", ");
            let sql = format!(
                "WITH batch (n, issue_id, kind, value, seen_day) AS (VALUES {values}) \
                 SELECT batch.n, known.issue_id FROM batch LEFT JOIN issue_terms known \
                 ON known.issue_id = batch.issue_id AND known.kind = batch.kind AND known.value = batch.value \
                 WHERE known.issue_id IS NULL OR known.last_seen_day < batch.seen_day ORDER BY batch.n"
            );
            &*Box::leak(sql.into_boxed_str())
        })
        .collect()
});

/// The upsert of 1 to `ROWS` rows. A batch has each row one time, so no statement changes a row twice.
static INSERTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    (1..=ROWS)
        .map(|rows| {
            let values = vec!["(?, ?, ?, ?, ?ts)"; rows].join(", ");
            let sql = format!(
                "INSERT INTO issue_terms (project_id, issue_id, kind, value, last_seen_day) VALUES {values} \
                 ON CONFLICT (issue_id, kind, value) DO UPDATE SET last_seen_day = excluded.last_seen_day \
                 WHERE issue_terms.last_seen_day < excluded.last_seen_day"
            );
            &*Box::leak(sql.into_boxed_str())
        })
        .collect()
});

/// The most events of one step of `index_old_events`. One step is one write transaction.
pub const BACKFILL_STEP: i64 = 200;

/// An event that the ingest stored before `issue_terms`.
struct OldEvent {
    project_id: i64,
    issue_id: i64,
    day: String,
    /// The id of the user in the column of the event. `users_seen` counted it already.
    user_id: Option<String>,
    search: SearchValues,
    tags: Vec<(String, String)>,
}

/// Adds the values of the next `limit` old events, the newest first, so the errors of today are in
/// the search first. Returns false when no old event is left.
///
/// `users_seen` counted only the users with an id before. The step counts the other ones: a user
/// with only a username or an email, that the issue does not have yet. A step that stops at any point
/// can run again, because one transaction writes its rows, the counts and the new position. The step
/// writes the position only when the job still has the one that it read: the start of another server
/// can open the job again in between, and the next step then reads the new position.
pub async fn index_old_events(limit: i64) -> laravel::Result<bool> {
    let Some((mut first, mut end, mut before)) = db::query!(
        "SELECT first_event_id, end_event_id, before_event_id FROM search_backfill WHERE finished_at IS NULL"
    )
    .select_as::<(i64, i64, i64)>()
    .await?
    .into_iter()
    .next() else {
        return Ok(false);
    };

    if end == 0 {
        (first, before) = start_backfill().await?;
        end = before;
    }

    // Outside of the write transaction: to read and unpack the payloads takes the most time.
    let (next, count, events) = old_events(first, before, limit).await?;
    let done = count < limit;

    let moved = transaction::write(async |tx| {
        let pg = db::default_connection()?.driver() == Driver::Postgres;
        let ids: Vec<i64> = events.iter().map(|event| event.issue_id).collect();
        // A person can delete an issue after the read.
        let issues: HashSet<i64> = if ids.is_empty() {
            HashSet::new()
        } else {
            db::query!(
                tx,
                "SELECT id FROM issues WHERE id IN ({...ids}) AND deleted_at IS NULL"
            )
            .select_as::<i64>()
            .await?
            .into_iter()
            .collect()
        };
        let mut terms = IssueTerms::default();
        let mut users: BTreeMap<i64, i64> = BTreeMap::new();
        let known = KnownNames::default();

        for event in events.iter().filter(|event| issues.contains(&event.issue_id)) {
            if event.user_id.is_none()
                && let Some(key) = &event.search.users.key
                && terms
                    .is_new_user(tx, pg, &known, event.issue_id, key, &event.day)
                    .await?
            {
                *users.entry(event.issue_id).or_default() += 1;
            }
            terms.add_values(
                (event.project_id, event.issue_id),
                &event.day,
                &event.search,
                &event.tags,
            );
        }

        // The rows of the issues first, as the ingest does, so the two do not lock each other.
        for (&issue_id, &count) in &users {
            db::query!(
                tx,
                "UPDATE issues SET users_seen = users_seen + {count} WHERE id = {issue_id}"
            )
            .update()
            .await?;
        }
        terms.write(tx, pg, &known, &mut KnownNames::default()).await?;
        let moved = if done {
            db::query!(
                tx,
                "UPDATE search_backfill SET before_event_id = {next}, finished_at = CURRENT_TIMESTAMP \
                 WHERE before_event_id = {before} AND end_event_id = {end}"
            )
            .update()
            .await?
        } else {
            db::query!(
                tx,
                "UPDATE search_backfill SET before_event_id = {next} \
                 WHERE before_event_id = {before} AND end_event_id = {end}"
            )
            .update()
            .await?
        };

        Ok(moved)
    })
    .await?;

    Ok(!done || moved == 0)
}

/// Keeps the id of the newest event that the ingest wrote. Each batch with a stored event calls it in
/// its transaction. On Postgres, a batch does not wait for another one that holds the row: a mark that
/// is too low only makes the next start read some events again.
pub(super) async fn mark_newest(tx: &mut Transaction<'_>, pg: bool, id: i64) -> laravel::Result<()> {
    let sql = if pg {
        "UPDATE search_backfill SET last_event_id = ? WHERE id IN \
         (SELECT id FROM search_backfill WHERE last_event_id < ? FOR UPDATE SKIP LOCKED)"
    } else {
        "UPDATE search_backfill SET last_event_id = ? WHERE last_event_id < ?"
    };
    q(tx, pg, sql).bind(id).bind(id).update().await?;

    Ok(())
}

/// Opens the job again when the database has events that the ingest of this version did not write:
/// an old version ran after this one, so the search does not have its events. The worker calls it
/// before its first write. It reads one row and the newest id.
pub async fn reopen_backfill() -> laravel::Result<()> {
    let Some((first, end, last, finished)) = db::query!(
        "SELECT first_event_id, end_event_id, last_event_id, \
         CAST(CASE WHEN finished_at IS NULL THEN 0 ELSE 1 END AS BIGINT) FROM search_backfill"
    )
    .select_as::<(i64, i64, i64, i64)>()
    .await?
    .into_iter()
    .next() else {
        return Ok(());
    };
    let finished = finished == 1;

    // A job that did not start yet reads each event that exists then.
    if !finished && end == 0 {
        return Ok(());
    }

    let newest = db::query!("SELECT COALESCE(MAX(id), 0) FROM events")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    let known = last.max(end - 1);

    if newest <= known {
        return Ok(());
    }

    // A job that did not end keeps its oldest event, and reads again from the newest one.
    let first = if finished { known + 1 } else { first };
    let end = newest + 1;
    transaction::write(async |_| {
        db::query!(
            "UPDATE search_backfill SET first_event_id = {first}, end_event_id = {end}, before_event_id = {end}, \
             finished_at = NULL, last_event_id = {newest}"
        )
        .update()
        .await?;

        Ok(())
    })
    .await?;
    tracing::info!("The database has events of an old version. A job adds them to the issue search.");

    Ok(())
}

/// Sets the range of the events that the job reads: all the events that exist at its first run.
/// Returns the first id and the id above the last one.
async fn start_backfill() -> laravel::Result<(i64, i64)> {
    // Two subqueries: SQLite finds one `MIN` or one `MAX` in the index, and reads all of it for both.
    let (first, end) =
        db::query!("SELECT COALESCE((SELECT MIN(id) FROM events), 0), COALESCE((SELECT MAX(id) FROM events) + 1, 1)")
            .select_as::<(i64, i64)>()
            .await?
            .into_iter()
            .next()
            .unwrap_or((0, 1));

    transaction::write(async |_| {
        db::query!(
            "UPDATE search_backfill SET first_event_id = {first}, end_event_id = {end}, before_event_id = {end}"
        )
        .update()
        .await?;

        Ok(())
    })
    .await?;

    Ok((first, end))
}

/// The events below `before`, with the values that the search can find: the new position, the number
/// of rows and the events.
async fn old_events(first: i64, before: i64, limit: i64) -> laravel::Result<(i64, i64, Vec<OldEvent>)> {
    let rows = db::query!(
        "SELECT id, project_id, issue_id, CAST(received_at AS TEXT), user_id, payload FROM events \
         WHERE id < {before} AND id >= {first} ORDER BY id DESC LIMIT {limit}"
    )
    .select_as::<(i64, i64, i64, String, Option<String>, Vec<u8>)>()
    .await?;
    let Some(next) = rows.last().map(|row| row.0) else {
        return Ok((first, 0, Vec::new()));
    };
    let mut tags: HashMap<i64, Vec<(String, String)>> = HashMap::new();

    // Postgres has no tag row in `issue_terms`.
    if db::default_connection()?.driver() == Driver::Sqlite {
        let ids: Vec<i64> = rows.iter().map(|row| row.0).collect();

        for (event_id, key, value) in
            db::query!("SELECT event_id, key, value FROM event_tags WHERE event_id IN ({...ids})")
                .select_as::<(i64, String, String)>()
                .await?
        {
            tags.entry(event_id).or_default().push((key, value));
        }
    }

    let count = rows.len() as i64;
    let events = rows
        .into_iter()
        .map(|(id, project_id, issue_id, received_at, user_id, payload)| {
            let mut search = stored_values(&payload);

            // An event of an old version can have the id only in its column.
            if let Some(user_id) = user_id.as_deref()
                && search.users.key.is_none()
            {
                search.users = UserValues::new(Some(user_id), None, None);
            }

            OldEvent {
                project_id,
                issue_id,
                day: format!("{} 00:00:00", received_at.get(..10).unwrap_or(&received_at)),
                user_id,
                search,
                tags: tags.remove(&id).unwrap_or_default(),
            }
        })
        .collect();

    Ok((next, count, events))
}

/// The users and the path of a stored payload. A damaged payload has none.
fn stored_values(payload: &[u8]) -> SearchValues {
    let Ok(event) = event_payload::decode(payload) else {
        return SearchValues::default();
    };
    let text = |of: &str, key: &str| match event.get(of)?.get(key)? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    let users = UserValues::new(
        text("user", "id").as_deref(),
        text("user", "username").as_deref(),
        text("user", "email").as_deref(),
    );
    let path = text("request", "url").and_then(|url| search::path(&url));

    SearchValues { users, path }
}
