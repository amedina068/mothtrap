//! The limit for each issue at the door: the first events of a loop take tokens of the rate
//! limits, and the others are only counted.
//!
//! The door knows the events of a loop by their signature (`ingest_core::signature`). Two events
//! with one signature go into one issue and use one key. The signature needs the CPU work of the
//! worker, so a healthy event does not pay for it: a signature cannot reach the limit before its
//! project has that number of events in the clock minute. The door counts the events of each
//! project, and it computes signatures only above the limit. Thus a loop can send up to two times
//! the limit the usual way.
//!
//! Each event after the limit of its signature is a repeat. It takes no token of the key and of the
//! project, so a loop cannot use the limit that the other issues need. A repeat of a browser key
//! takes a token of the client address, or of the key and the project when the address has no
//! bucket (`RateLimiter::take_repeats`).
//!
//! The repeats of a signature stay in memory as one held record: the first repeat, and the id
//! hashes of the others. The `ingest-counts` tick puts each held record into the spool every 2
//! seconds, when the server gets its stop signal, and at the end of the stop. Thus a loop costs one
//! record for each signature in 2 seconds, not one record for each event. A process that is killed
//! loses the counts of at most 2 seconds. The issue and its stored events are in the spool before
//! that.
//!
//! The memory has a limit for all projects and a limit of one tenth for each project, so a flood of
//! one project does not stop the protection of the others. Over a limit, an event goes the usual
//! way.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use ingest_core::signature;

use crate::ingest::pipeline::worker::{Meta, id_hash};

/// The most signatures that the limiter counts in one minute. An entry has 24 bytes.
const MAX_SIGNATURES: usize = 20_000;

/// The most bytes of the held records.
const MAX_HELD_BYTES: usize = 16 * 1024 * 1024;

/// One project gets at most this part of the signatures and of the bytes.
const PROJECT_PART: usize = 10;

/// The bytes of one id hash.
const ID_BYTES: usize = size_of::<u64>();

/// The hash of the project, the key and the signature of an event.
pub type Signature = u64;

/// The repeats of one signature that wait for the spool.
#[derive(Debug)]
pub struct Held {
    /// The meta of the first repeat, with the ids of the others and the time of the last one.
    pub meta: Meta,
    /// The JSON of the first repeat.
    pub data: Vec<u8>,
    /// The bytes of the record in memory.
    size: usize,
}

/// One event of a batch, for `IssueLimiter::plan`.
#[derive(Debug, Clone, Copy)]
pub struct Signed {
    pub signature: Signature,
    /// The bytes that the event needs when it is the first repeat of its signature.
    pub size: usize,
}

/// Which events of a batch are repeats. The plan changes no count: an event counts only when it
/// got a token (`IssueLimiter::count`).
#[derive(Debug, Default)]
pub struct Plan {
    /// One value for each event of the batch.
    pub repeats: Vec<bool>,
    /// The events of each signature before the batch.
    seen: HashMap<Signature, i64>,
}

impl Plan {
    /// The events of the signature that went the usual way before the batch.
    pub fn seen(&self, signature: Signature) -> i64 {
        self.seen.get(&signature).copied().unwrap_or(0)
    }
}

#[derive(Default)]
struct Project {
    /// The events of the minute, for the limit that starts the signatures.
    events: i64,
    /// The signatures of the minute in `State::seen`.
    signatures: usize,
    held_bytes: usize,
}

#[derive(Default)]
struct State {
    /// The clock minute of `seen` and of the project counts.
    minute: i64,
    /// The events of each signature in the minute that went the usual way.
    seen: HashMap<Signature, i64>,
    projects: BTreeMap<i64, Project>,
    held: HashMap<Signature, Held>,
    held_bytes: usize,
    /// True after the stop signal: the limiter holds no new repeat.
    closed: bool,
}

#[derive(Default)]
pub struct IssueLimiter {
    /// A random key for each process, so a sender cannot make two events with one hash.
    hasher: RandomState,
    state: Mutex<State>,
}

impl IssueLimiter {
    /// The hash of the signature of an event of the key.
    pub fn signature(&self, project_id: i64, key_id: i64, signature: &signature::Signature) -> Signature {
        self.hasher.hash_one((project_id, key_id, signature))
    }

    /// Counts the events of a batch on the project. Returns the events of the project in this
    /// minute before the batch.
    pub fn count_project(&self, project_id: i64, events: usize, now: DateTime<Utc>) -> i64 {
        let mut state = self.state(now);
        let count = &mut state.projects.entry(project_id).or_default().events;
        let before = *count;
        *count = count.saturating_add(i64::try_from(events).unwrap_or(i64::MAX));
        before
    }

    /// Finds the repeats of a batch of one project: the events after the first `limit` events of
    /// their signature in this minute. An event with no signature goes the usual way.
    pub fn plan(&self, project_id: i64, limit: i64, events: &[Option<Signed>], now: DateTime<Utc>) -> Plan {
        let state = self.state(now);
        let mut plan = Plan::default();
        let mut in_batch: HashMap<Signature, i64> = HashMap::new();
        let mut new_bytes = 0;
        // The signatures with a new held record of this batch.
        let mut new_held = HashSet::new();
        for event in events {
            let Some(event) = event else {
                plan.repeats.push(false);
                continue;
            };
            let seen = state.seen.get(&event.signature).copied().unwrap_or(0);
            plan.seen.insert(event.signature, seen);
            let usual = in_batch.entry(event.signature).or_default();
            let is_held = state.held.contains_key(&event.signature) || new_held.contains(&event.signature);
            let bytes = new_bytes + if is_held { ID_BYTES } else { event.size };
            let repeat = seen + *usual >= limit && !state.closed && state.has_room(project_id, bytes);
            if repeat {
                new_bytes = bytes;
                new_held.insert(event.signature);
            } else {
                *usual += 1;
            }
            plan.repeats.push(repeat);
        }
        plan
    }

    /// Counts the events that went the usual way and got a token. A signature with no free place
    /// does not count, so its events go the usual way.
    pub fn count(&self, project_id: i64, signatures: impl IntoIterator<Item = Signature>, now: DateTime<Utc>) {
        let mut state = self.state(now);
        let State { seen, projects, .. } = &mut *state;
        let project = projects.entry(project_id).or_default();
        for signature in signatures {
            if let Some(count) = seen.get_mut(&signature) {
                *count += 1;
            } else if seen.len() < MAX_SIGNATURES && project.signatures < MAX_SIGNATURES / PROJECT_PART {
                project.signatures += 1;
                seen.insert(signature, 1);
            }
        }
    }

    /// Holds one repeat until the next `take_held`. `first` makes the held record of the first
    /// repeat.
    pub fn hold(
        &self,
        signature: Signature,
        id: &str,
        received_at: &str,
        first: impl FnOnce() -> (Meta, Vec<u8>, usize),
    ) {
        let mut state = self.lock();
        let (project_id, bytes) = if let Some(held) = state.held.get_mut(&signature) {
            held.meta.others.push(id_hash(id));
            received_at.clone_into(&mut held.meta.received_at);
            held.size += ID_BYTES;
            (held.meta.project_id, ID_BYTES)
        } else {
            let (meta, data, size) = first();
            let project_id = meta.project_id;
            state.held.insert(signature, Held { meta, data, size });
            (project_id, size)
        };
        state.add_bytes(project_id, bytes);
    }

    /// The held records, and an empty memory.
    pub fn take_held(&self) -> Vec<(Signature, Held)> {
        let mut state = self.lock();
        state.held_bytes = 0;
        for project in state.projects.values_mut() {
            project.held_bytes = 0;
        }
        std::mem::take(&mut state.held).into_iter().collect()
    }

    /// Holds the records again that the spool did not take. A repeat that came after `take_held`
    /// joins its record.
    pub fn restore(&self, records: Vec<(Signature, Held)>) {
        let mut state = self.lock();
        for (signature, held) in records {
            let project_id = held.meta.project_id;
            let bytes = if let Some(newer) = state.held.get_mut(&signature) {
                let bytes = (held.meta.others.len() + 1) * ID_BYTES;
                newer.meta.others.push(id_hash(&held.meta.event_id));
                newer.meta.others.extend(held.meta.others);
                newer.size += bytes;
                bytes
            } else {
                let size = held.size;
                state.held.insert(signature, held);
                size
            };
            state.add_bytes(project_id, bytes);
        }
    }

    /// Stops the hold: each later event goes the usual way, into the spool. The server calls it when
    /// it gets the stop signal.
    pub fn close(&self) {
        self.lock().closed = true;
    }

    /// The state, with the counts of the minute of `now`.
    fn state(&self, now: DateTime<Utc>) -> MutexGuard<'_, State> {
        let minute = now.timestamp().div_euclid(60);
        let mut state = self.lock();
        if state.minute != minute {
            state.minute = minute;
            state.seen.clear();
            state.projects.retain(|_, project| project.held_bytes > 0);
            for project in state.projects.values_mut() {
                project.events = 0;
                project.signatures = 0;
            }
        }
        state
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// True when the held records of the project can grow by `bytes`.
    fn has_room(&self, project_id: i64, bytes: usize) -> bool {
        let project = self.projects.get(&project_id).map_or(0, |project| project.held_bytes);
        project + bytes <= MAX_HELD_BYTES / PROJECT_PART && self.held_bytes + bytes <= MAX_HELD_BYTES
    }

    fn add_bytes(&mut self, project_id: i64, bytes: usize) {
        self.held_bytes += bytes;
        self.projects.entry(project_id).or_default().held_bytes += bytes;
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use ingest_core::model::{Endpoint, Protocol};

    use super::*;
    use crate::ingest::pipeline::worker::Source;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_797_069_600 + seconds, 0).unwrap()
    }

    fn meta(project_id: i64, id: &str) -> Meta {
        let source = Source {
            protocol: Protocol::Rustybar,
            endpoint: Endpoint::Batch,
            project_id,
            key_id: 1,
            browser: false,
        };
        Meta::new(&source, id.to_owned(), &at(0), None)
    }

    fn id(number: u128) -> String {
        uuid::Uuid::from_u128(number).to_string()
    }

    #[expect(clippy::unnecessary_wraps, reason = "a plan takes a list of options")]
    fn signed(signature: Signature, size: usize) -> Option<Signed> {
        Some(Signed { signature, size })
    }

    /// Plans one event and counts it when it is not a repeat. Returns true for a repeat.
    fn send(limiter: &IssueLimiter, project: i64, signature: Signature, limit: i64, second: i64) -> bool {
        let repeat = limiter
            .plan(project, limit, &[signed(signature, 10)], at(second))
            .repeats[0];
        if !repeat {
            limiter.count(project, [signature], at(second));
        }
        repeat
    }

    #[test]
    fn a_signature_repeats_after_its_limit_and_starts_again_in_the_next_minute() {
        let limiter = IssueLimiter::default();
        let repeats = |signature, second| {
            (0..5)
                .map(|_| send(&limiter, 1, signature, 3, second))
                .collect::<Vec<_>>()
        };

        assert_eq!(repeats(1, 0), [false, false, false, true, true]);
        // Another signature has its own count.
        assert_eq!(repeats(2, 1), [false, false, false, true, true]);
        assert_eq!(repeats(1, 59), [true; 5]);
        assert_eq!(repeats(1, 60), [false, false, false, true, true]);
    }

    #[test]
    fn a_plan_counts_the_events_of_its_batch_and_changes_no_count() {
        let limiter = IssueLimiter::default();
        let batch = [signed(1, 10), None, signed(1, 10), signed(2, 10), signed(1, 10)];

        for _ in 0..2 {
            let plan = limiter.plan(1, 2, &batch, at(0));
            assert_eq!(plan.repeats, [false, false, false, false, true]);
            assert_eq!(plan.seen(1), 0);
        }
        limiter.count(1, [1, 1], at(0));
        let plan = limiter.plan(1, 2, &batch, at(0));
        assert_eq!(plan.repeats, [true, false, true, false, true]);
        assert_eq!(plan.seen(1), 2);
    }

    #[test]
    fn the_events_of_a_project_count_for_each_minute() {
        let limiter = IssueLimiter::default();
        assert_eq!(limiter.count_project(1, 60, at(0)), 0);
        assert_eq!(limiter.count_project(1, 60, at(59)), 60);
        assert_eq!(limiter.count_project(2, 1, at(59)), 0);
        assert_eq!(limiter.count_project(1, 1, at(60)), 0);
    }

    #[test]
    fn the_repeats_of_a_signature_are_one_record_with_each_id() {
        let limiter = IssueLimiter::default();
        let hold = |signature, number, time: &str| {
            let id = id(number);
            limiter.hold(signature, &id, time, || (meta(1, &id), b"{}".to_vec(), 100));
        };
        for (number, time) in [(1, "1"), (2, "2"), (3, "3")] {
            hold(7, number, time);
        }
        hold(8, 4, "4");

        let shape = |mut held: Vec<(Signature, Held)>| {
            held.sort_by_key(|(signature, _)| *signature);
            let shape = held
                .iter()
                .map(|(signature, held)| (*signature, held.meta.event_id.clone(), held.meta.others.clone()))
                .collect::<Vec<_>>();
            (shape, held)
        };
        let hash = |number| id_hash(&id(number));
        let (records, held) = shape(limiter.take_held());
        assert_eq!(records, [(7, id(1), vec![hash(2), hash(3)]), (8, id(4), vec![])]);
        assert_eq!(held[0].1.meta.received_at, "3");
        assert!(limiter.take_held().is_empty());

        // The spool was full: the records come back and join the new repeats.
        hold(7, 5, "5");
        limiter.restore(held);
        let bytes = 100 + 3 * ID_BYTES + 100;
        assert_eq!(limiter.lock().held_bytes, bytes);
        assert_eq!(limiter.lock().projects[&1].held_bytes, bytes);
        let (records, _) = shape(limiter.take_held());
        assert_eq!(
            records,
            [(7, id(5), vec![hash(1), hash(2), hash(3)]), (8, id(4), vec![])]
        );
    }

    #[test]
    fn one_project_gets_one_tenth_of_the_signatures() {
        let limiter = IssueLimiter::default();
        let most = MAX_SIGNATURES as u64 / PROJECT_PART as u64;
        for signature in 0..=most {
            assert!(!send(&limiter, 1, signature, 1, 0));
        }
        assert_eq!(limiter.lock().seen.len() as u64, most);
        assert!(send(&limiter, 1, 0, 1, 0));
        assert!(
            !send(&limiter, 1, most, 1, 0),
            "a signature with no place goes the usual way"
        );

        // Another project has its own places.
        assert!(!send(&limiter, 2, 1_000_000, 1, 0));
        assert!(send(&limiter, 2, 1_000_000, 1, 0));
    }

    #[test]
    fn one_project_gets_one_tenth_of_the_held_bytes() {
        let limiter = IssueLimiter::default();
        limiter.count(1, [1, 2], at(0));
        limiter.count(2, [3], at(0));
        let repeats = |project, events: &[Option<Signed>]| limiter.plan(project, 1, events, at(0)).repeats;
        let part = MAX_HELD_BYTES / PROJECT_PART;

        // The first event of a batch uses the place of the second one.
        assert_eq!(repeats(1, &[signed(1, part - 4), signed(2, part)]), [true, false]);

        limiter.hold(1, &id(1), "1", || (meta(1, &id(1)), Vec::new(), part - ID_BYTES));
        assert_eq!(
            repeats(1, &[signed(1, 1), signed(1, 1)]),
            [true, false],
            "each id needs its bytes"
        );
        assert_eq!(repeats(1, &[signed(2, 10)]), [false]);
        assert_eq!(repeats(2, &[signed(3, 10)]), [true]);

        limiter.take_held();
        assert_eq!(repeats(1, &[signed(2, 10)]), [true]);
    }

    #[test]
    fn a_closed_limiter_holds_no_new_repeat() {
        let limiter = IssueLimiter::default();
        assert!(!send(&limiter, 1, 1, 1, 0));
        assert!(send(&limiter, 1, 1, 1, 0));
        limiter.close();
        assert!(!send(&limiter, 1, 1, 1, 0));
    }
}
