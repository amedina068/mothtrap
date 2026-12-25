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
//! When a request has a key that the cache does not have, the ingest looks for the key in the
//! database one time (`snapshot_with`). When the database has the key, the cache loads the tables
//! at once. `key_lookups` limits these reads.
//!
//! The cache also keeps the time when each key was last used. It writes
//! `project_keys.last_used_at` at most one time each minute for each key.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration as StdDuration;

use crate::ingest::key_lookups::KeyLookups;
use crate::ingest::store::{self, KeyRow, Stamp, ThresholdRule};
use chrono::{DateTime, Duration, Utc};
use ingest_core::scrub::Scrubber;

/// The minimum time between two writes of `last_used_at` for one key.
const LAST_USED_INTERVAL: Duration = Duration::seconds(60);

/// The longest time that a request waits for the read of an unknown key.
const LOOKUP_WAIT: StdDuration = StdDuration::from_secs(1);

/// The settings of a project that the ingest uses.
#[derive(Debug, Clone)]
pub struct Project {
    pub id: i64,
    pub scrubber: Scrubber,
    pub rate_limit_per_minute: Option<i64>,
    /// The events of one issue each minute that keep their details. `None` means no limit.
    pub issue_limit_per_minute: Option<i64>,
}

#[derive(Default)]
pub struct Snapshot {
    /// The keys by `public_key`.
    pub keys: HashMap<String, KeyRow>,
    pub projects: HashMap<i64, Arc<Project>>,
    pub rules: Vec<ThresholdRule>,
    stamp: Stamp,
    /// The stamp of the last load by `refresh`. The checks are 5 seconds apart, but a `reload` can
    /// come in the same second as a check, so it does not count.
    checked: Stamp,
    /// True when the check before this one had the same stamp. Then a change in the second of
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
    /// One load at a time. Else a slow load could put an older state over a newer one, and a key
    /// that is turned off could work until the next check.
    loading: tokio::sync::Mutex<()>,
    lookups: KeyLookups,
    /// One read of an unknown key at a time. The other requests with a new key wait for its load.
    looking: tokio::sync::Mutex<()>,
    used: Mutex<HashMap<i64, KeyUse>>,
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
            loading: tokio::sync::Mutex::new(()),
            lookups: KeyLookups::default(),
            looking: tokio::sync::Mutex::new(()),
            used: Mutex::new(HashMap::new()),
        }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The snapshot for a request with the key `stored`. When the cache does not have the key, it
    /// looks for the key in the database one time, inside the limits of `key_lookups`.
    pub async fn snapshot_with(&self, stored: &str, address: &str, now: DateTime<Utc>) -> Arc<Snapshot> {
        let current = self.snapshot();
        if current.keys.contains_key(stored) || !self.lookups.allows(stored, address, now) {
            return current;
        }
        let problem = match tokio::time::timeout(LOOKUP_WAIT, self.look_up(stored, address, now)).await {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.to_string()),
            Err(_) => Some("the database did not answer in time".to_owned()),
        };
        if let Some(error) = problem
            && self.lookups.stop(now)
        {
            tracing::warn!(%error, "The ingest cannot look for a new key. A new key works after the next check of the keys.");
        }
        self.snapshot()
    }

    async fn look_up(&self, stored: &str, address: &str, now: DateTime<Utc>) -> laravel::Result<()> {
        let _one = self.looking.lock().await;
        if self.snapshot().keys.contains_key(stored) || !self.lookups.take(stored, address, now) {
            return Ok(());
        }
        if store::has_key(stored).await? {
            return self.reload().await;
        }
        self.lookups.remember_wrong(stored, now);
        Ok(())
    }

    /// Loads the tables again when the stamp changed, or one more time after
    /// a load with a new stamp. Returns true when it loaded them.
    pub async fn refresh(&self) -> laravel::Result<bool> {
        let _one = self.loading.lock().await;
        let stamp = store::load_stamp().await?;
        let current = self.snapshot();
        if stamp == current.stamp && current.settled {
            return Ok(false);
        }
        let settled = stamp == current.checked;
        self.load_with(stamp.clone(), stamp, settled).await?;
        Ok(true)
    }

    /// Loads the tables now. The next check loads them again, because a change in the same second
    /// can follow this load.
    pub async fn reload(&self) -> laravel::Result<()> {
        let _one = self.loading.lock().await;
        let stamp = store::load_stamp().await?;
        let checked = self.snapshot().checked.clone();
        self.load_with(stamp, checked, false).await
    }

    async fn load_with(&self, stamp: Stamp, checked: Stamp, settled: bool) -> laravel::Result<()> {
        let keys = store::load_keys().await?;
        let projects = store::load_projects().await?;
        let rules = store::load_threshold_rules().await?;

        let projects = projects
            .into_iter()
            .map(|row| {
                let rules = json_column(row.scrub_rules.as_deref());
                let allowed = json_column(row.scrub_allow.as_deref());
                let project = Project {
                    id: row.id,
                    scrubber: Scrubber::new(row.scrub_defaults, rules.as_ref())
                        .with_allowed(allowed.as_ref())
                        .with_hidden_emails(row.hide_emails),
                    rate_limit_per_minute: row.rate_limit_per_minute,
                    issue_limit_per_minute: row.issue_limit_per_minute,
                };
                (row.id, Arc::new(project))
            })
            .collect();
        let snapshot = Snapshot {
            keys: keys.into_iter().map(|key| (key.public_key.clone(), key)).collect(),
            projects,
            rules,
            stamp,
            checked,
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
}

/// The value of a JSON column. A text that is not JSON gives `None`.
fn json_column(text: Option<&str>) -> Option<serde_json::Value> {
    text.and_then(|text| serde_json::from_str(text).ok())
}
