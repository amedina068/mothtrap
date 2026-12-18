//! The source maps of the worker. The worker applies the uploaded maps to the JavaScript frames
//! before the scrubber and the grouping (`ingest_core::symbolicate`).
//!
//! - The rows of a release, and the row of a debug id, stay in memory for 30 seconds. A batch
//!   reads each new (project, release) pair and each new debug id one time ([`SourceMaps::prefetch`]).
//! - The parsed maps stay in an LRU cache with a size bound: the weight of a map is 3 times the
//!   size of its file. A map that is larger than the bound is parsed for one batch only.
//! - The worker writes `last_used_at` of a map at most one time each hour.
//!
//! The maps come only from the uploads on disk. The worker never downloads a map.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use ingest_core::model::Event;
use ingest_core::symbolicate::{self, Maps, SourceMap};

use crate::ingest::store::source_maps::{self as store, MapRow};

/// The time that the rows of a release or of a debug id stay in memory. A new upload shows after at
/// most this time.
pub const ROWS_TTL: Duration = Duration::from_secs(30);

/// The time between two writes of `last_used_at` of one map.
pub const TOUCH_EVERY: Duration = Duration::from_secs(3600);

/// The time between two warnings about the same map that does not read or parse.
const WARN_EVERY: Duration = Duration::from_secs(3600);

/// The weight of a parsed map, as a multiple of the size of its file.
const WEIGHT_PER_BYTE: u64 = 3;

/// The maps that one event can use: its project, its release and the debug ids of `debug_meta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub project_id: i64,
    pub release: Option<String>,
    pub debug_ids: Vec<String>,
}

impl Need {
    /// The need of an event with a script frame and a release or a debug id. Other events need no
    /// map.
    pub fn of(project_id: i64, event: &Event) -> Option<Self> {
        if !symbolicate::has_script_frames(event) {
            return None;
        }
        let mut debug_ids: Vec<String> = symbolicate::debug_ids(event).into_values().collect();
        debug_ids.sort();
        debug_ids.dedup();
        let release = event.release.clone();
        if release.is_none() && debug_ids.is_empty() {
            return None;
        }
        Some(Self {
            project_id,
            release,
            debug_ids,
        })
    }
}

/// The shared state of the source maps of the worker.
pub struct SourceMaps {
    folder: PathBuf,
    cache_bytes: u64,
    state: Mutex<State>,
}

/// A project id and a release version, or a project id and a debug id.
type Key = (i64, String);

/// The rows of a release and the time of their read.
type ReleaseRows = (Instant, Arc<Vec<MapRow>>);

#[derive(Default)]
struct State {
    releases: HashMap<Key, ReleaseRows>,
    debug_ids: HashMap<Key, (Instant, Option<MapRow>)>,
    parsed: Lru,
    /// The maps that did not read or parse, with the time of the last warning.
    broken: HashMap<String, Instant>,
    /// The last write of `last_used_at` of each map.
    touched: HashMap<i64, Instant>,
}

impl SourceMaps {
    /// The maps in `folder` (`MOTHTRAP_SOURCE_MAP_DIR`), with a cache of `cache_bytes`.
    pub fn new(folder: PathBuf, cache_bytes: u64) -> Self {
        Self {
            folder,
            cache_bytes,
            state: Mutex::new(State::default()),
        }
    }

    /// Reads the rows that the needs ask for and that are not in memory, or are older than
    /// `ROWS_TTL`. A database error leaves the rows out: the events of the batch keep their
    /// minified frames.
    pub async fn prefetch(&self, needs: &[Need]) {
        let now = Instant::now();
        let (releases, debug_ids) = self.missing(needs, now);

        for (project_id, version) in releases {
            match store::release_maps(project_id, &version).await {
                Ok(rows) => {
                    self.lock()
                        .releases
                        .insert((project_id, version), (now, Arc::new(rows)));
                }
                Err(error) => {
                    tracing::warn!(%error, project_id, "The worker cannot read the source maps of a release.");
                    return;
                }
            }
        }
        for (project_id, debug_id) in debug_ids {
            match store::debug_id_map(project_id, &debug_id).await {
                Ok(row) => {
                    self.lock().debug_ids.insert((project_id, debug_id), (now, row));
                }
                Err(error) => {
                    tracing::warn!(%error, project_id, "The worker cannot read the source map of a debug id.");
                    return;
                }
            }
        }
    }

    /// The maps of one batch. The batch keeps the maps that are too large for the cache.
    pub fn batch(self: &Arc<Self>) -> Batch {
        Batch {
            maps: Arc::clone(self),
            local: HashMap::new(),
            used: HashSet::new(),
        }
    }

    /// Writes `last_used_at` of each used map that the worker did not touch in the last hour. An
    /// error is logged, and the next use tries again.
    pub async fn touch(&self, used: HashSet<i64>, now: &DateTime<Utc>) {
        let due: Vec<i64> = {
            let state = self.lock();
            used.into_iter()
                .filter(|id| state.touched.get(id).is_none_or(|time| time.elapsed() >= TOUCH_EVERY))
                .collect()
        };
        for id in due {
            match store::touch_map(id, now).await {
                Ok(()) => {
                    self.lock().touched.insert(id, Instant::now());
                }
                Err(error) => {
                    tracing::warn!(%error, source_map_id = id, "The worker cannot write the last use of a source map.");
                    return;
                }
            }
        }
    }

    /// The count of parsed maps in the cache and the sum of their weights.
    pub fn cached(&self) -> (usize, u64) {
        let state = self.lock();
        (state.parsed.entries.len(), state.parsed.total)
    }

    fn missing(&self, needs: &[Need], now: Instant) -> (BTreeSet<Key>, BTreeSet<Key>) {
        let state = self.lock();
        let fresh = |time: &Instant| now.duration_since(*time) < ROWS_TTL;
        let mut releases = BTreeSet::new();
        let mut debug_ids = BTreeSet::new();
        for need in needs {
            if let Some(release) = &need.release {
                let key = (need.project_id, release.clone());
                if !state.releases.get(&key).is_some_and(|(time, _)| fresh(time)) {
                    releases.insert(key);
                }
            }
            for debug_id in &need.debug_ids {
                let key = (need.project_id, debug_id.clone());
                if !state.debug_ids.get(&key).is_some_and(|(time, _)| fresh(time)) {
                    debug_ids.insert(key);
                }
            }
        }
        (releases, debug_ids)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The row of the map of a frame: the map of the debug id, else the map of the release whose
    /// `source_file` is the best candidate of the URL.
    fn row(&self, project_id: i64, release: Option<&str>, url: &str, debug_id: Option<&str>) -> Option<MapRow> {
        let state = self.lock();
        if let Some(debug_id) = debug_id
            && let Some((_, Some(row))) = state.debug_ids.get(&(project_id, debug_id.to_owned()))
        {
            return Some(row.clone());
        }
        let (_, rows) = state.releases.get(&(project_id, release?.to_owned()))?;
        symbolicate::candidates(url)
            .iter()
            .find_map(|name| rows.iter().find(|row| row.source_file == *name))
            .cloned()
    }

    /// The parsed map of the row from the cache, else from its file, and true when the cache keeps
    /// it. Runs on a blocking thread.
    fn load(&self, project_id: i64, row: &MapRow) -> Option<(Arc<SourceMap>, bool)> {
        {
            let mut state = self.lock();
            if let Some(map) = state.parsed.get(&row.sha256) {
                return Some((map, true));
            }
            if state
                .broken
                .get(&row.sha256)
                .is_some_and(|time| time.elapsed() < WARN_EVERY)
            {
                return None;
            }
        }
        let path = self
            .folder
            .join(project_id.to_string())
            .join(format!("{}.map", row.sha256));
        let parsed = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| symbolicate::parse(&bytes).map_err(|error| error.to_string()));
        let map = match parsed {
            Ok(map) => Arc::new(map),
            Err(error) => {
                tracing::warn!(%error, project_id, source_map_id = row.id, "The worker cannot use a source map.");
                self.lock().broken.insert(row.sha256.clone(), Instant::now());
                return None;
            }
        };
        let weight = u64::try_from(row.size)
            .unwrap_or(u64::MAX)
            .saturating_mul(WEIGHT_PER_BYTE);
        let cached = self
            .lock()
            .parsed
            .insert(row.sha256.clone(), Arc::clone(&map), weight, self.cache_bytes);

        Some((map, cached))
    }
}

/// The maps of one batch of the worker.
pub struct Batch {
    maps: Arc<SourceMaps>,
    /// The maps of this batch that are too large for the cache.
    local: HashMap<String, Arc<SourceMap>>,
    used: HashSet<i64>,
}

impl Batch {
    /// The maps of one event.
    pub fn resolver(&mut self, project_id: i64, release: Option<&str>) -> Resolver<'_> {
        Resolver {
            batch: self,
            project_id,
            release: release.map(str::to_owned),
        }
    }

    /// The ids of the maps that the batch used.
    pub fn into_used(self) -> HashSet<i64> {
        self.used
    }
}

/// The maps of one event: the maps of its release, and the maps of its debug ids.
pub struct Resolver<'a> {
    batch: &'a mut Batch,
    project_id: i64,
    release: Option<String>,
}

impl Maps for Resolver<'_> {
    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        let row = self
            .batch
            .maps
            .row(self.project_id, self.release.as_deref(), url, debug_id)?;
        if let Some(map) = self.batch.local.get(&row.sha256) {
            self.batch.used.insert(row.id);
            return Some(Arc::clone(map));
        }
        let (map, cached) = self.batch.maps.load(self.project_id, &row)?;
        if !cached {
            self.batch.local.insert(row.sha256.clone(), Arc::clone(&map));
        }
        self.batch.used.insert(row.id);

        Some(map)
    }
}

/// A least-recently-used cache of parsed maps, with a bound on the sum of the weights.
#[derive(Default)]
struct Lru {
    entries: HashMap<String, (Arc<SourceMap>, u64, u64)>,
    total: u64,
    clock: u64,
}

impl Lru {
    fn get(&mut self, key: &str) -> Option<Arc<SourceMap>> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(key).map(|(map, _, used)| {
            *used = clock;
            Arc::clone(map)
        })
    }

    /// Adds the map, and removes the least recently used maps until the sum fits the limit. A map
    /// that is heavier than the limit is not added. Returns true when the map is in the cache.
    fn insert(&mut self, key: String, map: Arc<SourceMap>, weight: u64, limit: u64) -> bool {
        if weight > limit {
            return false;
        }
        if let Some((_, old, _)) = self.entries.remove(&key) {
            self.total -= old;
        }
        while self.total + weight > limit {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, _, used))| *used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some((_, old, _)) = self.entries.remove(&oldest) {
                self.total -= old;
            }
        }
        self.clock += 1;
        self.total += weight;
        self.entries.insert(key, (map, weight, self.clock));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Arc<SourceMap> {
        Arc::new(
            symbolicate::parse(br#"{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA"}"#).expect("a map"),
        )
    }

    #[test]
    fn the_cache_removes_the_least_recently_used_map_first() {
        let mut lru = Lru::default();
        assert!(lru.insert("a".into(), map(), 40, 100));
        assert!(lru.insert("b".into(), map(), 40, 100));
        assert!(lru.get("a").is_some());
        assert!(lru.insert("c".into(), map(), 40, 100));

        assert!(lru.get("a").is_some());
        assert!(lru.get("b").is_none(), "b is the least recently used map");
        assert!(lru.get("c").is_some());
        assert_eq!(lru.total, 80);
    }

    #[test]
    fn a_map_heavier_than_the_limit_is_not_cached() {
        let mut lru = Lru::default();
        assert!(lru.insert("a".into(), map(), 40, 100));
        assert!(!lru.insert("huge".into(), map(), 101, 100));
        assert!(lru.get("a").is_some(), "a heavy map removes nothing");
        assert_eq!(lru.total, 40);
    }
}
