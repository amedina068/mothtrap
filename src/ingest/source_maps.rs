//! The source maps of the worker. The worker applies the uploaded maps to the JavaScript frames
//! before the scrubber and the grouping (`ingest_core::symbolicate`).
//!
//! - The rows of a release, and the row of a debug id, stay in memory for 30 seconds. A batch
//!   reads each new (project, release) pair one time, and up to 500 new debug ids in one query
//!   ([`SourceMaps::prefetch`]). The rows in memory have a limit, because the releases and the ids come
//!   from the events, and a public browser key can send any text.
//! - The parsed maps stay in an LRU cache with a size bound: the weight of a map is 3 times the
//!   size of its file. A map that is larger than the bound is parsed for one batch only.
//! - One event makes the worker parse at most 50 MB of map files ([`EVENT_BYTES`]). The first map always
//!   parses, and a map in memory is free.
//! - The worker writes `last_used_at` of a map at most one time each hour.
//!
//! The maps come only from the uploads on disk. The worker never downloads a map.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

/// The most bytes of map files that one event makes the worker parse. An event can name 100 maps of
/// different builds, and a set that is larger than the cache made each event parse all of them again.
pub const EVENT_BYTES: u64 = 50 * 1024 * 1024;

/// The most releases, and the most debug ids, whose rows stay in memory.
const MAX_ROWS: usize = 10_000;

/// The most debug ids of one query.
const QUERY_IDS: usize = 500;

/// The time between two warnings about the same map that does not read or parse. A map that does not
/// parse waits for this time, because its content never changes.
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
        if !symbolicate::can_change(event) {
            return None;
        }
        Some(Self {
            project_id,
            release: event.release.clone(),
            debug_ids: symbolicate::needed_debug_ids(event),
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
    /// The maps that did not read or parse.
    broken: HashMap<String, Broken>,
    /// The last write of `last_used_at` of each map.
    touched: HashMap<i64, Instant>,
}

/// What the memory has about a map.
enum Known {
    Parsed(Arc<SourceMap>),
    Broken,
    Nothing,
}

/// A map that did not read or parse.
struct Broken {
    since: Instant,
    /// The time before the next try.
    wait: Duration,
    warned: Instant,
}

/// Makes room in the rows of a cache before a batch adds its own. The old rows go first.
fn make_room<V>(rows: &mut HashMap<Key, V>, read_at: impl Fn(&V) -> Instant, now: Instant) {
    if rows.len() < MAX_ROWS {
        return;
    }
    rows.retain(|_, row| now.duration_since(read_at(row)) < ROWS_TTL);
    if rows.len() >= MAX_ROWS {
        rows.clear();
    }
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
        for (project_id, debug_ids) in debug_ids {
            for ids in debug_ids.chunks(QUERY_IDS) {
                match store::debug_id_maps(project_id, ids).await {
                    Ok(mut rows) => {
                        let mut state = self.lock();
                        for id in ids {
                            let row = rows.remove(id);
                            state.debug_ids.insert((project_id, id.clone()), (now, row));
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, project_id, "The worker cannot read the source maps of the debug ids.");
                        return;
                    }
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
                    let mut state = self.lock();
                    if state.touched.len() >= MAX_ROWS {
                        state.touched.retain(|_, time| time.elapsed() < TOUCH_EVERY);
                    }
                    state.touched.insert(id, Instant::now());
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

    /// The releases, and the debug ids of each project, that the needs ask for and that are not fresh
    /// in memory.
    fn missing(&self, needs: &[Need], now: Instant) -> (BTreeSet<Key>, BTreeMap<i64, Vec<String>>) {
        let mut state = self.lock();
        make_room(&mut state.releases, |(time, _)| *time, now);
        make_room(&mut state.debug_ids, |(time, _)| *time, now);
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
        let mut by_project: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for (project_id, debug_id) in debug_ids {
            by_project.entry(project_id).or_default().push(debug_id);
        }
        (releases, by_project)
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

    /// What the memory has about the map of the row.
    fn known(&self, row: &MapRow) -> Known {
        let mut state = self.lock();
        if let Some(map) = state.parsed.get(&row.sha256) {
            return Known::Parsed(map);
        }
        let broken = state.broken.get(&row.sha256);
        if broken.is_some_and(|broken| broken.since.elapsed() < broken.wait) {
            return Known::Broken;
        }
        Known::Nothing
    }

    /// The parsed map of the row from its file, and true when the cache keeps it. Runs on a blocking
    /// thread.
    fn load(&self, project_id: i64, row: &MapRow) -> Option<(Arc<SourceMap>, bool)> {
        let path = self
            .folder
            .join(project_id.to_string())
            .join(format!("{}.map", row.sha256));
        // A new upload can write a file that is not on the disk now, so the next try is soon.
        let parsed = std::fs::read(&path)
            .map_err(|error| (error.to_string(), ROWS_TTL))
            .and_then(|bytes| symbolicate::parse(&bytes).map_err(|error| (error.to_string(), WARN_EVERY)));
        let map = match parsed {
            Ok(map) => Arc::new(map),
            Err((error, wait)) => {
                self.refuse(project_id, row, &error, wait);
                return None;
            }
        };
        self.lock().broken.remove(&row.sha256);
        let weight = u64::try_from(row.size)
            .unwrap_or(u64::MAX)
            .saturating_mul(WEIGHT_PER_BYTE);
        let cached = self
            .lock()
            .parsed
            .insert(row.sha256.clone(), Arc::clone(&map), weight, self.cache_bytes);

        Some((map, cached))
    }

    /// Keeps a map that did not read or parse away for `wait`. The log gets one warning each hour.
    fn refuse(&self, project_id: i64, row: &MapRow, error: &str, wait: Duration) {
        let now = Instant::now();
        let mut state = self.lock();
        let last = state.broken.get(&row.sha256).map(|broken| broken.warned);
        let warned = last.filter(|time| now.duration_since(*time) < WARN_EVERY);
        if warned.is_none() {
            tracing::warn!(%error, project_id, source_map_id = row.id, "The worker cannot use a source map.");
        }
        if state.broken.len() >= MAX_ROWS {
            state.broken.retain(|_, broken| broken.since.elapsed() < broken.wait);
        }
        state.broken.insert(
            row.sha256.clone(),
            Broken {
                since: now,
                wait,
                warned: warned.unwrap_or(now),
            },
        );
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
            parsed_bytes: None,
            over_limit: false,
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
    /// The size of the files that the event made the worker parse. `None` before the first file.
    parsed_bytes: Option<u64>,
    /// True when the last lookup gave no map because of [`EVENT_BYTES`].
    over_limit: bool,
}

impl Resolver<'_> {
    /// Counts a file of the event. False when the file puts the event over its limit. The first file
    /// always fits, because an app can have one large bundle.
    fn count(&mut self, size: i64) -> bool {
        let size = u64::try_from(size).unwrap_or(u64::MAX);
        let total = self.parsed_bytes.map_or(size, |bytes| bytes.saturating_add(size));
        if self.parsed_bytes.is_some() && total > EVENT_BYTES {
            return false;
        }
        self.parsed_bytes = Some(total);
        true
    }
}

impl Maps for Resolver<'_> {
    fn over_limit(&self) -> bool {
        self.over_limit
    }

    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        self.over_limit = false;
        let row = self
            .batch
            .maps
            .row(self.project_id, self.release.as_deref(), url, debug_id)?;
        if let Some(map) = self.batch.local.get(&row.sha256) {
            self.batch.used.insert(row.id);
            return Some(Arc::clone(map));
        }
        let map = match self.batch.maps.known(&row) {
            Known::Parsed(map) => map,
            Known::Broken => return None,
            Known::Nothing => {
                if !self.count(row.size) {
                    self.over_limit = true;
                    return None;
                }
                let (map, cached) = self.batch.maps.load(self.project_id, &row)?;
                if !cached {
                    self.batch.local.insert(row.sha256.clone(), Arc::clone(&map));
                }
                map
            }
        };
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

    /// The keys of the rows come from the events, and a public key can send any text.
    #[test]
    fn the_rows_in_memory_have_a_limit() {
        let now = Instant::now();
        let old = now.checked_sub(ROWS_TTL).expect("a time before now");
        let mut rows: HashMap<Key, Instant> = (0..MAX_ROWS).map(|id| ((1, id.to_string()), old)).collect();
        rows.insert((1, "fresh".into()), now);
        make_room(&mut rows, |time| *time, now);
        assert_eq!(rows.len(), 1, "the old rows go first");

        let mut rows: HashMap<Key, Instant> = (0..MAX_ROWS).map(|id| ((1, id.to_string()), now)).collect();
        make_room(&mut rows, |time| *time, now);
        assert!(rows.is_empty(), "the next batch reads its rows again");
    }

    /// A delete and a new upload of the same content write the same file again.
    #[test]
    fn a_missing_file_has_a_new_try_soon_and_a_bad_map_has_not() {
        let folder = std::env::temp_dir().join(format!("mothtrap-maps-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("1")).expect("make the folder");
        let maps = SourceMaps::new(folder.clone(), 1_000_000);
        let row = |sha256: &str| MapRow {
            id: 1,
            source_file: "~/a.js".into(),
            sha256: sha256.into(),
            size: 10,
        };
        std::fs::write(folder.join("1/bad.map"), "{").expect("write the bad map");

        assert!(maps.load(1, &row("gone")).is_none());
        assert!(maps.load(1, &row("bad")).is_none());

        let wait = |sha256: &str| maps.lock().broken.get(sha256).map(|broken| broken.wait);
        assert_eq!(wait("gone"), Some(ROWS_TTL));
        assert_eq!(wait("bad"), Some(WARN_EVERY));
        std::fs::remove_dir_all(folder).expect("remove the folder");
    }

    /// An event can name 100 maps. The event parses 50 MB of files, the first file always parses, and a
    /// map in memory is free.
    #[test]
    fn one_event_parses_a_limited_size_of_files() {
        let folder = std::env::temp_dir().join(format!("mothtrap-maps-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("1")).expect("make the folder");
        let maps = Arc::new(SourceMaps::new(folder.clone(), 1024 * 1024 * 1024));
        let half = i64::try_from(EVENT_BYTES / 2).expect("a size");
        let mut rows = Vec::new();
        for (id, size) in [("first", 3 * half), ("a", half), ("b", half), ("c", 1)] {
            let content = r#"{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA"}"#;
            std::fs::write(folder.join(format!("1/{id}.map")), content).expect("write the map");
            rows.push(MapRow {
                id: 1,
                source_file: format!("~/{id}.js"),
                sha256: id.into(),
                size,
            });
        }
        maps.lock()
            .releases
            .insert((1, "1.0".into()), (Instant::now(), Arc::new(rows)));

        let mut batch = maps.batch();
        let mut event = |names: &[&str]| -> Vec<(bool, bool)> {
            let mut resolver = batch.resolver(1, Some("1.0"));
            names
                .iter()
                .map(|name| {
                    let found = resolver
                        .map_for(&format!("https://a.example/{name}.js"), None)
                        .is_some();
                    (found, resolver.over_limit())
                })
                .collect()
        };
        let (map, skipped) = ((true, false), (false, true));

        assert_eq!(
            event(&["first", "a", "first", "none"]),
            [map, skipped, map, (false, false)]
        );
        assert_eq!(event(&["first", "a", "b", "c", "a"]), [map, map, map, skipped, map]);
        assert_eq!(
            event(&["c", "a", "b"]),
            [map, map, map],
            "the next event has its own limit"
        );
        std::fs::remove_dir_all(folder).expect("remove the folder");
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
