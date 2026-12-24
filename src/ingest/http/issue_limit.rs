//! The limit for each issue at the door: the first events of a loop take tokens of the rate
//! limits, and the others are only counted.
//!
//! The door knows an event by its signature (`ingest_core::signature`), because only the worker
//! can compute the issue. In each clock minute, the first `issue_limit_per_minute` events of a
//! signature go the usual way. Each later event is a repeat. It takes no token of the key and of
//! the project, so a loop cannot use the limit that the other issues need.
//!
//! The repeats of a signature stay in memory as one held record: the first repeat and a count. The
//! `ingest-counts` tick puts each held record into the spool every 2 seconds and at shutdown. Thus
//! a loop costs one record for each signature in 2 seconds, not one record for each event. A
//! process that is killed loses the counts of at most 2 seconds. The issue and its stored events
//! are in the spool before that.
//!
//! The memory has a limit: `MAX_SIGNATURES` signatures and `MAX_HELD_BYTES` bytes. Over the limit,
//! an event goes the usual way.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::{Mutex, PoisonError};

use bytes::Bytes;
use chrono::{DateTime, Utc};
use ingest_core::signature;

use crate::ingest::pipeline::worker::Meta;

/// The most signatures that the limiter counts in one minute. An entry has 24 bytes.
const MAX_SIGNATURES: usize = 20_000;

/// The most bytes of the held records.
const MAX_HELD_BYTES: usize = 16 * 1024 * 1024;

/// The signature of an event in its project.
pub type Signature = u64;

/// The repeats of one signature that wait for the spool.
#[derive(Debug)]
pub struct Held {
    /// The meta of the first repeat, with the count and the time of the last repeat.
    pub meta: Meta,
    /// The JSON of the first repeat.
    pub data: Vec<u8>,
}

#[derive(Default)]
struct State {
    /// The clock minute of `seen`.
    minute: i64,
    /// The events of each signature in the minute that went the usual way.
    seen: HashMap<Signature, i64>,
    held: HashMap<Signature, Held>,
    held_bytes: usize,
}

#[derive(Default)]
pub struct IssueLimiter {
    /// A random key for each process, so a sender cannot make two events with one signature.
    hasher: RandomState,
    state: Mutex<State>,
}

impl IssueLimiter {
    /// The signature of the `data` object of an event, or `None` for an event that goes the usual
    /// way.
    pub fn signature(&self, project_id: i64, data: &[u8]) -> Option<Signature> {
        let facts = signature::facts(std::str::from_utf8(data).ok()?)?;
        Some(self.hasher.hash_one((project_id, facts)))
    }

    /// Counts one event of the signature. Returns true when the event is a repeat: the signature
    /// already has `limit` events in this minute.
    pub fn is_repeat(&self, signature: Signature, limit: i64, now: DateTime<Utc>) -> bool {
        let minute = now.timestamp().div_euclid(60);
        let mut state = self.state();
        if state.minute != minute {
            state.minute = minute;
            state.seen.clear();
        }
        let seen = state.seen.get(&signature).copied().unwrap_or(0);
        if seen >= limit {
            return state.held_bytes < MAX_HELD_BYTES || state.held.contains_key(&signature);
        }
        if seen > 0 || state.seen.len() < MAX_SIGNATURES {
            state.seen.insert(signature, seen + 1);
        }
        false
    }

    /// Holds one repeat until the next `take_held`. `first` makes the held record of the first
    /// repeat.
    pub fn hold(&self, signature: Signature, received_at: &str, data: &Bytes, first: impl FnOnce() -> Meta) {
        let mut state = self.state();
        if let Some(held) = state.held.get_mut(&signature) {
            held.meta.repeat = held.meta.repeat.saturating_add(1);
            received_at.clone_into(&mut held.meta.received_at);
            return;
        }
        state.held_bytes += data.len();
        state.held.insert(
            signature,
            Held {
                meta: first(),
                // A copy: a slice keeps the whole body of the request in memory.
                data: data.to_vec(),
            },
        );
    }

    /// The held records, and an empty memory.
    pub fn take_held(&self) -> Vec<(Signature, Held)> {
        let mut state = self.state();
        state.held_bytes = 0;
        std::mem::take(&mut state.held).into_iter().collect()
    }

    /// Holds the records again that the spool did not take. A repeat that came after `take_held`
    /// joins its record.
    pub fn restore(&self, records: Vec<(Signature, Held)>) {
        let mut state = self.state();
        for (signature, held) in records {
            if let Some(newer) = state.held.get_mut(&signature) {
                newer.meta.repeat = newer.meta.repeat.saturating_add(held.meta.repeat);
            } else {
                state.held_bytes += held.data.len();
                state.held.insert(signature, held);
            }
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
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

    fn meta(id: &str) -> Meta {
        let source = Source {
            protocol: Protocol::Rustybar,
            endpoint: Endpoint::Batch,
            project_id: 1,
            key_id: 1,
        };
        Meta::new(&source, id.to_owned(), &at(0), None)
    }

    #[test]
    fn a_signature_repeats_after_its_limit_and_starts_again_in_the_next_minute() {
        let limiter = IssueLimiter::default();
        let repeats = |signature, second| {
            (0..5)
                .map(|_| limiter.is_repeat(signature, 3, at(second)))
                .collect::<Vec<_>>()
        };

        assert_eq!(repeats(1, 0), [false, false, false, true, true]);
        // Another signature has its own count.
        assert_eq!(repeats(2, 1), [false, false, false, true, true]);
        assert_eq!(repeats(1, 59), [true; 5]);
        assert_eq!(repeats(1, 60), [false, false, false, true, true]);
    }

    #[test]
    fn the_repeats_of_a_signature_are_one_record() {
        let limiter = IssueLimiter::default();
        let data = Bytes::from_static(b"{}");
        for (id, time) in [("a", "1"), ("b", "2"), ("c", "3")] {
            limiter.hold(7, time, &data, || meta(id));
        }
        limiter.hold(8, "4", &data, || meta("d"));

        let mut held = limiter.take_held();
        held.sort_by_key(|(signature, _)| *signature);
        let shape = |held: &[(Signature, Held)]| {
            held.iter()
                .map(|(signature, held)| (*signature, held.meta.event_id.clone(), held.meta.repeat))
                .collect::<Vec<_>>()
        };
        assert_eq!(shape(&held), [(7, "a".into(), 3), (8, "d".into(), 1)]);
        assert_eq!(held[0].1.meta.received_at, "3");
        assert!(limiter.take_held().is_empty());

        // The spool was full: the records come back and join the new repeats.
        limiter.hold(7, "5", &data, || meta("e"));
        limiter.restore(held);
        let mut held = limiter.take_held();
        held.sort_by_key(|(signature, _)| *signature);
        assert_eq!(shape(&held), [(7, "e".into(), 4), (8, "d".into(), 1)]);
    }

    #[test]
    fn the_memory_of_the_limiter_has_a_limit() {
        let limiter = IssueLimiter::default();
        for signature in 0..MAX_SIGNATURES as u64 {
            assert!(!limiter.is_repeat(signature, 1, at(0)));
        }
        // One more signature goes the usual way, and it does not count.
        let more = MAX_SIGNATURES as u64;
        assert!(!limiter.is_repeat(more, 1, at(0)));
        assert!(!limiter.is_repeat(more, 1, at(0)));
        assert_eq!(limiter.state().seen.len(), MAX_SIGNATURES);

        let large = Bytes::from(vec![b' '; MAX_HELD_BYTES]);
        assert!(limiter.is_repeat(1, 1, at(0)));
        limiter.hold(1, "1", &large, || meta("a"));
        assert!(limiter.is_repeat(1, 1, at(0)), "a held signature costs no more memory");
        assert!(!limiter.is_repeat(2, 1, at(0)), "a new held record has no room");
    }
}
