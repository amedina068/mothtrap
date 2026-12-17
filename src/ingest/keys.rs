//! The memory cache of the keys, the projects and the threshold rules.
//!
//! The cache reloads when the row count or `MAX(updated_at)` of
//! `project_keys`, `projects` or `alert_rules` changes. The ingest checks
//! every 5 seconds (`docs/schema.md`).
//!
//! `updated_at` has whole seconds. A change in the same second as a load,
//! after the load, does not change the stamp. So after each load with a new
//! stamp, the next check loads the tables one more time. That load sees the
//! change. A change in a later second makes a new stamp.
//!
//! The cache also keeps the time when each key was last used. It writes
//! `project_keys.last_used_at` at most one time each minute for each key.
//!
//! v0.4.0 deprecates the Sentry and Rollbar keys. The cache gives one warning for each of these
//! keys each day (UTC) that a request uses the key. It keeps the day of the last warning in memory.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use crate::ingest::store::{self, KeyRow, Stamp, ThresholdRule};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use ingest_core::scrub::Scrubber;

/// The minimum time between two writes of `last_used_at` for one key.
const LAST_USED_INTERVAL: Duration = Duration::seconds(60);

/// The settings of a project that the ingest uses.
#[derive(Debug, Clone)]
pub struct Project {
    pub id: i64,
    pub grouping_version: i64,
    pub scrubber: Scrubber,
    pub rate_limit_per_minute: Option<i64>,
}

#[derive(Default)]
pub struct Snapshot {
    /// The keys by `public_key`.
    pub keys: HashMap<String, KeyRow>,
    pub projects: HashMap<i64, Arc<Project>>,
    pub rules: Vec<ThresholdRule>,
    stamp: Stamp,
    /// True when the load before this one had the same stamp. Then a change in the second of
    /// the stamp came before this load. False after a load with a new stamp: the next check
    /// loads again, because a change in the same second can follow the load.
    settled: bool,
    /// True after a load from the database. The empty cache of the start is false.
    loaded: bool,
}

impl Snapshot {
    pub fn project(&self, id: i64) -> Option<&Arc<Project>> {
        self.projects.get(&id)
    }

    /// True when the snapshot came from the database. An empty cache that never loaded does not
    /// know the projects, so the worker must not drop an event of an unknown project with it.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }
}

struct KeyUse {
    last_used: DateTime<Utc>,
    last_written: Option<DateTime<Utc>>,
}

pub struct KeyCache {
    snapshot: RwLock<Arc<Snapshot>>,
    used: Mutex<HashMap<i64, KeyUse>>,
    /// The day (UTC) of the last deprecation warning of each Sentry or Rollbar key.
    warned: Mutex<HashMap<i64, NaiveDate>>,
}

impl Default for KeyCache {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyCache {
    /// Makes an empty cache. `reload` loads it.
    pub fn new() -> Self {
        Self {
            snapshot: RwLock::new(Arc::new(Snapshot::default())),
            used: Mutex::new(HashMap::new()),
            warned: Mutex::new(HashMap::new()),
        }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Loads the tables again when the stamp changed, or one more time after
    /// a load with a new stamp. Returns true when it loaded them.
    pub async fn refresh(&self) -> laravel::Result<bool> {
        let stamp = store::load_stamp().await?;
        let current = self.snapshot();
        if stamp == current.stamp && current.settled {
            return Ok(false);
        }
        self.load_with(stamp).await?;
        Ok(true)
    }

    /// Loads the tables now.
    pub async fn reload(&self) -> laravel::Result<()> {
        let stamp = store::load_stamp().await?;
        self.load_with(stamp).await
    }

    async fn load_with(&self, stamp: Stamp) -> laravel::Result<()> {
        let settled = stamp == self.snapshot().stamp;
        let keys = store::load_keys().await?;
        let projects = store::load_projects().await?;
        let rules = store::load_threshold_rules().await?;

        let projects = projects
            .into_iter()
            .map(|row| {
                let rules = row
                    .scrub_rules
                    .as_deref()
                    .and_then(|text| serde_json::from_str(text).ok());
                let project = Project {
                    id: row.id,
                    grouping_version: row.grouping_version,
                    scrubber: Scrubber::new(row.scrub_defaults, rules.as_ref()),
                    rate_limit_per_minute: row.rate_limit_per_minute,
                };
                (row.id, Arc::new(project))
            })
            .collect();
        let snapshot = Snapshot {
            keys: keys.into_iter().map(|key| (key.public_key.clone(), key)).collect(),
            projects,
            rules,
            stamp,
            settled,
            loaded: true,
        };
        *self.snapshot.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(snapshot);
        Ok(())
    }

    /// Records that a request used the key.
    pub fn mark_used(&self, key_id: i64, now: DateTime<Utc>) {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        used.entry(key_id)
            .and_modify(|entry| entry.last_used = entry.last_used.max(now))
            .or_insert(KeyUse {
                last_used: now,
                last_written: None,
            });
    }

    /// Writes `last_used_at` for the keys that a request used after the last
    /// write, when the last write is at least one minute old. Returns the
    /// number of keys that it wrote.
    pub async fn flush_used(&self, now: DateTime<Utc>) -> laravel::Result<usize> {
        let due: Vec<(i64, DateTime<Utc>)> = {
            let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
            used.iter()
                .filter(|(_, entry)| match entry.last_written {
                    None => true,
                    Some(written) => entry.last_used > written && now - written >= LAST_USED_INTERVAL,
                })
                .map(|(id, entry)| (*id, entry.last_used))
                .collect()
        };
        for (id, last_used) in &due {
            store::touch_key(*id, last_used).await?;
        }
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        for (id, _) in &due {
            if let Some(entry) = used.get_mut(id) {
                entry.last_written = Some(now);
            }
        }
        Ok(due.len())
    }

    /// The deprecation warnings of the Sentry and Rollbar keys that a request used on the day of
    /// `now` (UTC), and that got no warning on that day. Each line names the project and the id
    /// of the key, never the key value. The caller logs the lines.
    pub async fn legacy_warnings(&self, now: DateTime<Utc>) -> laravel::Result<Vec<String>> {
        let today = now.date_naive();
        let snapshot = self.snapshot();
        let due: Vec<(i64, i64, String)> = {
            let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
            let mut warned = self.warned.lock().unwrap_or_else(PoisonError::into_inner);
            let mut due = Vec::new();
            let mut keys: Vec<&KeyRow> = snapshot.keys.values().collect();
            keys.sort_by_key(|key| key.id);
            for key in keys {
                let Some(protocol) = legacy_protocol(&key.kind) else {
                    continue;
                };
                let used_today = used
                    .get(&key.id)
                    .is_some_and(|entry| entry.last_used.date_naive() == today);
                if used_today && warned.get(&key.id) != Some(&today) {
                    warned.insert(key.id, today);
                    due.push((key.id, key.project_id, protocol.to_owned()));
                }
            }
            due
        };
        let mut lines = Vec::with_capacity(due.len());
        for (key_id, project_id, protocol) in due {
            let name = store::project_name(project_id)
                .await?
                .unwrap_or_else(|| project_id.to_string());
            lines.push(legacy_warning(&name, &protocol, key_id));
        }
        lines.sort();
        Ok(lines)
    }
}

/// The protocol name of a Sentry or Rollbar key, or `None` for another kind.
fn legacy_protocol(kind: &str) -> Option<&'static str> {
    match kind {
        "sentry" => Some("Sentry"),
        "rollbar" => Some("Rollbar"),
        _ => None,
    }
}

/// The daily warning of a Sentry or Rollbar key.
pub fn legacy_warning(project: &str, protocol: &str, key_id: i64) -> String {
    format!(
        "Project {project} still sends {protocol} payloads with key {key_id}. Move to the rustybar SDK before v1.0.0."
    )
}
