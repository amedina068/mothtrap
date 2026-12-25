//! The table `issue_clients`: the distinct browsers, systems and devices of each issue. The tag
//! filter of the issue list reads it.
//!
//! The device is text from the public browser key, so an issue keeps at most `MAX_VALUES` of them.
//! In most batches the table has each value already. Then the batch only reads.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use ingest_core::client::Client;
use laravel::db::Transaction;

use super::{NewEvent, q};

/// The most values of one key of an issue. The event keeps a value over the limit, but the filter
/// does not find it.
pub const MAX_VALUES: i64 = 100;

/// The most values of one lookup. Each one has 5 parameters, so a lookup has at most 500: below the
/// limit of old SQLite builds (999).
const LOOKUP_ROWS: usize = 100;

/// The names of the client of an event, with no version, for the filter and the tag summary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientNames {
    pub browser: Option<String>,
    pub os: Option<String>,
    pub device: Option<String>,
}

impl ClientNames {
    /// `is_tag` tells if the app sent a tag with this key. The tag wins, so no event has two values
    /// of one key.
    pub fn new(client: Client, is_tag: impl Fn(&str) -> bool) -> Self {
        Self {
            browser: client
                .browser
                .filter(|_| !is_tag("browser"))
                .map(|name| name.name.into()),
            os: client.os.filter(|_| !is_tag("os")).map(|name| name.name.into()),
            device: client.device.filter(|_| !is_tag("device")),
        }
    }

    pub fn values(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [("browser", &self.browser), ("os", &self.os), ("device", &self.device)]
            .into_iter()
            .filter_map(|(key, value)| Some((key, value.as_deref()?)))
    }
}

/// The issue, the key and the value.
type Name<'a> = (i64, &'static str, &'a str);

/// The values of a batch, each with its project and the day of its newest event.
#[derive(Default)]
pub(super) struct IssueClients<'a>(BTreeMap<Name<'a>, (i64, String)>);

impl<'a> IssueClients<'a> {
    pub(super) fn add(&mut self, project_id: i64, issue_id: i64, event: &'a NewEvent) {
        for (key, value) in event.client.values() {
            let day = event.received_day();
            let (_, newest) = self
                .0
                .entry((issue_id, key, value))
                .or_insert_with(|| (project_id, day.clone()));
            if *newest < day {
                *newest = day;
            }
        }
    }

    /// Writes the values that the table does not have, and the newer days.
    pub(super) async fn write(&self, tx: &mut Transaction<'_>, pg: bool) -> laravel::Result<()> {
        let rows: Vec<_> = self.0.iter().collect();
        let mut counts: HashMap<(i64, &str), i64> = HashMap::new();
        for chunk in rows.chunks(LOOKUP_ROWS) {
            for (index, is_new) in lookup(tx, pg, chunk).await? {
                let Some(&(name, (project_id, day))) = chunk.get(index) else {
                    continue;
                };
                let &(issue_id, key, value) = name;
                if is_new {
                    let count = match counts.get(&(issue_id, key)) {
                        Some(count) => *count,
                        None => count_of(tx, pg, issue_id, key).await?,
                    };
                    let is_full = count >= MAX_VALUES;
                    counts.insert((issue_id, key), count + i64::from(!is_full));
                    if is_full {
                        continue;
                    }
                }
                q(
                    tx,
                    pg,
                    "INSERT INTO issue_clients (project_id, issue_id, \"key\", \"value\", last_seen_day) \
                     VALUES (?, ?, ?, ?, ?ts) ON CONFLICT (issue_id, \"key\", \"value\") \
                     DO UPDATE SET last_seen_day = excluded.last_seen_day \
                     WHERE issue_clients.last_seen_day < excluded.last_seen_day",
                )
                .bind(*project_id)
                .bind(issue_id)
                .bind(key)
                .bind(value)
                .bind(day.as_str())
                .statement()
                .await?;
            }
        }
        Ok(())
    }
}

/// The rows of `chunk` that need a write: the index, and true when the table does not have the value.
async fn lookup(
    tx: &mut Transaction<'_>,
    pg: bool,
    chunk: &[(&Name<'_>, &(i64, String))],
) -> laravel::Result<Vec<(usize, bool)>> {
    let mut query = q(tx, pg, LOOKUPS[chunk.len() - 1]);
    for (index, ((issue_id, key, value), (_, day))) in chunk.iter().enumerate() {
        query = query
            .bind(index as i64)
            .bind(*issue_id)
            .bind(*key)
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

async fn count_of(tx: &mut Transaction<'_>, pg: bool, issue_id: i64, key: &str) -> laravel::Result<i64> {
    let count = q(
        tx,
        pg,
        "SELECT COUNT(*) FROM issue_clients WHERE issue_id = ? AND \"key\" = ?",
    )
    .bind(issue_id)
    .bind(key)
    .scalar::<i64>()
    .await?;
    Ok(count.unwrap_or(0))
}

/// The lookup of 1 to `LOOKUP_ROWS` values. Each one is a probe of the primary key.
static LOOKUPS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    (1..=LOOKUP_ROWS)
        .map(|rows| {
            let values = vec!["(?, ?, ?, ?, ?ts)"; rows].join(", ");
            let sql = format!(
                "WITH batch (n, issue_id, \"key\", \"value\", seen_day) AS (VALUES {values}) \
                 SELECT batch.n, known.issue_id FROM batch LEFT JOIN issue_clients known \
                 ON known.issue_id = batch.issue_id AND known.\"key\" = batch.\"key\" AND known.\"value\" = batch.\"value\" \
                 WHERE known.issue_id IS NULL OR known.last_seen_day < batch.seen_day ORDER BY batch.n"
            );
            &*Box::leak(sql.into_boxed_str())
        })
        .collect()
});
