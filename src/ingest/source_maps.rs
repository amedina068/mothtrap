//! The source maps of the worker. The worker applies the uploaded maps to the JavaScript frames
//! before the scrubber and the grouping (`ingest_core::symbolicate`).
//!
//! - The rows of a release, and the row of a debug id, stay in memory for 30 seconds. The answer that a
//!   debug id has no map stays for 5 seconds. A batch
//!   reads each new (project, release) pair one time, and up to 500 new debug ids in one query
//!   ([`SourceMaps::prefetch`]). The rows in memory have a limit, because the releases and the ids come
//!   from the events, and a public browser key can send any text.
//! - The parsed maps stay in an LRU cache with a size bound: the weight of a map is 3 times the
//!   size of its file. A map that is larger than the bound stays for one batch at most.
//! - One event uses at most 50 MB of map files ([`EVENT_BYTES`]). The first map always parses.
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

/// The time that the answer "no map" of a debug id stays in memory. Some servers build in the live folder,
/// so the first errors of a new file can arrive before its map.
pub const NO_MAP_TTL: Duration = Duration::from_secs(5);

/// The time between two writes of `last_used_at` of one map.
pub const TOUCH_EVERY: Duration = Duration::from_secs(3600);

/// The most bytes of map files that one event uses. An event can name 100 maps of different builds, and a
/// set that is larger than the cache makes each event parse all of them again. A map in memory counts too:
/// the frames of an event, and so its issue, must not depend on what the memory has.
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

/// The most weight of the maps that a batch keeps outside the cache: the maps of one event.
const LOCAL_WEIGHT: u64 = EVENT_BYTES * WEIGHT_PER_BYTE;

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

/// The size of the file of the map.
fn file_bytes(row: &MapRow) -> u64 {
    u64::try_from(row.size).unwrap_or(u64::MAX)
}

/// The weight of the parsed map.
fn weight(row: &MapRow) -> u64 {
    file_bytes(row).saturating_mul(WEIGHT_PER_BYTE)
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

    /// The maps of one batch. The batch keeps the last maps that are too large for the cache.
    pub fn batch(self: &Arc<Self>) -> Batch {
        Batch {
            maps: Arc::clone(self),
            local: Lru::default(),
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
                let known = state.debug_ids.get(&key).is_some_and(|(time, row)| match row {
                    Some(_) => fresh(time),
                    None => now.duration_since(*time) < NO_MAP_TTL,
                });
                if !known {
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
    /// `source_file` is the best candidate of the URL. The second value is true for the debug id.
    fn row(&self, project_id: i64, release: Option<&str>, url: &str, debug_id: Option<&str>) -> Option<(MapRow, bool)> {
        let state = self.lock();
        if let Some(debug_id) = debug_id
            && let Some((_, Some(row))) = state.debug_ids.get(&(project_id, debug_id.to_owned()))
        {
            return Some((row.clone(), true));
        }
        let (_, rows) = state.releases.get(&(project_id, release?.to_owned()))?;
        symbolicate::candidates(url)
            .iter()
            .find_map(|name| rows.iter().find(|row| row.source_file == *name))
            .map(|row| (row.clone(), false))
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
        let cached = self
            .lock()
            .parsed
            .insert(row.sha256.clone(), Arc::clone(&map), weight(row), self.cache_bytes);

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
    /// The last maps of this batch that are too large for the cache. Their weight has the limit
    /// [`LOCAL_WEIGHT`], or the weight of one map that is heavier.
    local: Lru,
    used: HashSet<i64>,
}

impl Batch {
    /// The maps of one event.
    pub fn resolver(&mut self, project_id: i64, release: Option<&str>) -> Resolver<'_> {
        Resolver {
            batch: self,
            project_id,
            release: release.map(str::to_owned),
            maps: HashMap::new(),
            bytes: 0,
            by_debug_id: false,
            over_limit: false,
        }
    }

    /// The parsed map of the row: from the memory, else from its file.
    fn map(&mut self, project_id: i64, row: &MapRow) -> Option<Arc<SourceMap>> {
        if let Some(map) = self.local.get(&row.sha256) {
            return Some(map);
        }
        match self.maps.known(row) {
            Known::Parsed(map) => Some(map),
            Known::Broken => None,
            Known::Nothing => {
                let (map, cached) = self.maps.load(project_id, row)?;
                if !cached {
                    let weight = weight(row);
                    self.local
                        .insert(row.sha256.clone(), Arc::clone(&map), weight, weight.max(LOCAL_WEIGHT));
                }
                Some(map)
            }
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
    /// The maps that the event used, by the SHA-256 of their content. `None` is a map that does not read
    /// or parse.
    maps: HashMap<String, Option<Arc<SourceMap>>>,
    /// The size of the files of `maps`.
    bytes: u64,
    /// True when the last lookup found its map by the debug id.
    by_debug_id: bool,
    /// True when the last lookup gave no map because of [`EVENT_BYTES`].
    over_limit: bool,
}

impl Maps for Resolver<'_> {
    fn by_debug_id(&self) -> bool {
        self.by_debug_id
    }

    fn over_limit(&self) -> bool {
        self.over_limit
    }

    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        self.over_limit = false;
        self.by_debug_id = false;
        let (row, by_debug_id) = self
            .batch
            .maps
            .row(self.project_id, self.release.as_deref(), url, debug_id)?;
        self.by_debug_id = by_debug_id;
        let map = if let Some(map) = self.maps.get(&row.sha256) {
            map.clone()
        } else {
            // The first map always fits, because an app can have one large bundle. Each different map
            // counts, also when it is in memory or does not parse.
            let bytes = self.bytes.saturating_add(file_bytes(&row));
            if bytes > EVENT_BYTES && !self.maps.is_empty() {
                self.over_limit = true;
                return None;
            }
            self.bytes = bytes;
            let map = self.batch.map(self.project_id, &row);
            self.maps.insert(row.sha256.clone(), map.clone());
            map
        };
        if map.is_some() {
            self.batch.used.insert(row.id);
        }

        map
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

    /// Writes small maps to the disk and gives them these sizes in the rows of the release `1.0`.
    fn maps_with_sizes(cache_bytes: u64, sizes: &[(&str, u64)]) -> (Arc<SourceMaps>, PathBuf) {
        let folder = std::env::temp_dir().join(format!("mothtrap-maps-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("1")).expect("make the folder");
        let maps = Arc::new(SourceMaps::new(folder.clone(), cache_bytes));
        let rows = sizes
            .iter()
            .map(|(id, size)| {
                let content = r#"{"version":3,"sources":["a.js"],"names":[],"mappings":"AAAA"}"#;
                std::fs::write(folder.join(format!("1/{id}.map")), content).expect("write the map");
                MapRow {
                    id: 1,
                    source_file: format!("~/{id}.js"),
                    sha256: (*id).into(),
                    size: i64::try_from(*size).expect("a size"),
                }
            })
            .collect();
        maps.lock()
            .releases
            .insert((1, "1.0".into()), (Instant::now(), Arc::new(rows)));
        (maps, folder)
    }

    fn url(name: &str) -> String {
        format!("https://a.example/{name}.js")
    }

    /// An event can name 100 maps. The event uses 50 MB of files, and the first file always parses. The
    /// result is the same when the maps are in memory, else the same error makes two issues.
    #[test]
    fn one_event_uses_a_limited_size_of_files() {
        let half = EVENT_BYTES / 2;
        let sizes = [("first", 3 * half), ("a", half), ("b", half), ("c", 1)];
        let (map, skipped) = ((true, false), (false, true));

        // A cache for all the maps, and no cache.
        for cache_bytes in [1024 * 1024 * 1024, 0] {
            let (maps, folder) = maps_with_sizes(cache_bytes, &sizes);
            let mut batch = maps.batch();
            let mut event = |names: &[&str]| -> Vec<(bool, bool)> {
                let mut resolver = batch.resolver(1, Some("1.0"));
                names
                    .iter()
                    .map(|name| (resolver.map_for(&url(name), None).is_some(), resolver.over_limit()))
                    .collect()
            };

            for memory in ["cold", "warm"] {
                assert_eq!(
                    event(&["first", "a", "first", "none"]),
                    [map, skipped, map, (false, false)],
                    "{memory}"
                );
                assert_eq!(
                    event(&["a", "b", "c", "a", "first"]),
                    [map, map, skipped, map, skipped],
                    "{memory}"
                );
                assert_eq!(event(&["c", "a", "b"]), [map, map, skipped], "{memory}");
            }
            std::fs::remove_dir_all(folder).expect("remove the folder");
        }
    }

    /// A batch has up to 500 events, and each one can name another map. The batch keeps the maps of one
    /// event. An event parses each of its maps one time, also when the cache holds only one of them.
    #[test]
    fn a_batch_keeps_a_limited_size_of_maps_outside_the_cache() {
        let half = EVENT_BYTES / 2;
        let names: Vec<String> = (0..10).map(|id| format!("m{id}")).collect();
        let sizes: Vec<(&str, u64)> = names.iter().map(|name| (name.as_str(), half)).collect();
        let (maps, folder) = maps_with_sizes(0, &sizes);
        let mut batch = maps.batch();
        let mut parsed = Vec::new();
        for name in &names {
            let map = batch.resolver(1, Some("1.0")).map_for(&url(name), None);
            parsed.push(Arc::downgrade(&map.expect("the map")));
        }
        let alive: Vec<bool> = parsed.iter().map(|map| map.upgrade().is_some()).collect();
        assert_eq!(alive, [[false; 8].as_slice(), &[true; 2]].concat(), "the last 50 MB");
        std::fs::remove_dir_all(folder).expect("remove the folder");

        let (maps, folder) = maps_with_sizes(half * WEIGHT_PER_BYTE, &sizes);
        let mut batch = maps.batch();
        let mut event = batch.resolver(1, Some("1.0"));
        assert!(event.map_for(&url("m0"), None).is_some());
        assert!(event.map_for(&url("m1"), None).is_some());
        assert_eq!(maps.cached().0, 1);
        std::fs::remove_dir_all(folder).expect("remove the folder");
        assert!(event.map_for(&url("m0"), None).is_some(), "the event has its map");
    }

    /// Some servers build in the live folder. The first errors of a new file then arrive before its map.
    #[test]
    fn a_debug_id_with_no_map_has_a_new_read_soon() {
        let maps = SourceMaps::new(PathBuf::new(), 0);
        let row = MapRow {
            id: 1,
            source_file: "~/a.js".into(),
            sha256: "a".into(),
            size: 1,
        };
        let start = Instant::now();
        maps.lock().debug_ids.extend([
            ((1, "known".to_owned()), (start, Some(row))),
            ((1, "unknown".to_owned()), (start, None)),
        ]);
        let needs = [Need {
            project_id: 1,
            release: None,
            debug_ids: vec!["known".into(), "unknown".into()],
        }];
        let missing = |seconds: u64| {
            let (_, ids) = maps.missing(&needs, start + Duration::from_secs(seconds));
            ids.into_values().flatten().collect::<Vec<_>>()
        };

        assert_eq!(missing(4), [""; 0]);
        assert_eq!(missing(5), ["unknown"]);
        assert_eq!(missing(30), ["known", "unknown"]);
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
