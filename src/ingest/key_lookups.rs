//! The limit of the database reads for a key that the cache does not have.
//!
//! A new key must work at once, so the ingest looks for an unknown key in the database one time
//! (`KeyCache::snapshot_with`). A flood of wrong keys must not load the database. So each clock second
//! has a number of reads, for each client address and in total. Over the number, an unknown key waits
//! for the next check of the cache.
//!
//! The ingest remembers a wrong key for the rest of the second. A key that a person makes one second
//! later is never in this memory. The memory is small, because each entry needs one of the reads.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};

use crate::ingest::http::ratelimit::address_key;

/// The reads of one second for all the addresses.
const TOTAL: usize = 20;
/// The reads of one second for one client address. One address cannot use the reads of the others.
const EACH_ADDRESS: usize = 5;

#[derive(Default)]
struct Second {
    /// The clock second of the other fields.
    at: i64,
    reads: usize,
    addresses: HashMap<String, usize>,
    /// The stored values of the keys that the database does not have.
    wrong: HashSet<String>,
}

#[derive(Default)]
pub struct KeyLookups {
    second: Mutex<Second>,
}

impl KeyLookups {
    /// True when the ingest can read the database for the key. It takes no read.
    pub fn allows(&self, stored: &str, address: &str, now: DateTime<Utc>) -> bool {
        self.second(now).allows(stored, &address_key(address))
    }

    /// Takes one read for the key. False when no read is left, or when the key is wrong.
    pub fn take(&self, stored: &str, address: &str, now: DateTime<Utc>) -> bool {
        let address = address_key(address);
        let mut second = self.second(now);
        let allowed = second.allows(stored, &address);
        if allowed {
            second.reads += 1;
            *second.addresses.entry(address.into_owned()).or_default() += 1;
        }
        allowed
    }

    /// Remembers that the database does not have the key. `now` is the time before the read.
    pub fn remember_wrong(&self, stored: &str, now: DateTime<Utc>) {
        let mut second = self.second(now);
        // A read that ends in a later second says nothing about that second.
        if second.at == now.timestamp() {
            second.wrong.insert(stored.to_owned());
        }
    }

    /// Stops the reads of this second, after an error of the database. True when this second still
    /// had reads: many requests can wait for one read, and one log line is sufficient.
    pub fn stop(&self, now: DateTime<Utc>) -> bool {
        std::mem::replace(&mut self.second(now).reads, TOTAL) < TOTAL
    }

    /// The second of `now`. A request that waited can bring the time of the second before: it then
    /// uses the reads of the current second.
    fn second(&self, now: DateTime<Utc>) -> MutexGuard<'_, Second> {
        let mut second = self.second.lock().unwrap_or_else(PoisonError::into_inner);
        let at = now.timestamp();
        let waited = (second.at - 5..second.at).contains(&at);
        if at != second.at && !waited {
            *second = Second {
                at,
                ..Second::default()
            };
        }
        second
    }
}

impl Second {
    fn allows(&self, stored: &str, address: &str) -> bool {
        self.reads < TOTAL
            && self.addresses.get(address).is_none_or(|reads| *reads < EACH_ADDRESS)
            && !self.wrong.contains(stored)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(second: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_797_069_600 + second, 0).unwrap()
    }

    /// The reads that 100 wrong keys get, each from the address that `address` gives.
    fn reads(lookups: &KeyLookups, second: i64, address: impl Fn(usize) -> String) -> usize {
        (0..100)
            .filter(|number| lookups.take(&format!("key {number}"), &address(*number), at(second)))
            .count()
    }

    #[test]
    fn each_second_has_a_number_of_reads() {
        let lookups = KeyLookups::default();
        let one = |_| "203.0.113.1".to_owned();
        let network = |number| format!("2001:db8::{number:x}");
        let many = |number| format!("198.51.100.{number}");

        assert_eq!(reads(&lookups, 0, one), EACH_ADDRESS);
        assert_eq!(reads(&lookups, 0, network), EACH_ADDRESS, "one /64 is one address");
        assert_eq!(reads(&lookups, 0, many), TOTAL - 2 * EACH_ADDRESS);
        assert!(!lookups.allows("new", "192.0.2.1", at(0)));
        assert_eq!(reads(&lookups, 1, many), TOTAL);
        assert_eq!(reads(&lookups, 0, many), 0, "a request that waited gets no new number");
        assert_eq!(reads(&lookups, -3600, many), TOTAL, "the clock goes back");
    }

    #[test]
    fn a_wrong_key_is_wrong_in_its_second_only() {
        let lookups = KeyLookups::default();
        assert!(lookups.take("key", "203.0.113.1", at(0)));
        lookups.remember_wrong("key", at(0));
        assert!(!lookups.allows("key", "203.0.113.2", at(0)));
        assert!(lookups.allows("key", "203.0.113.2", at(1)));

        // The read started in second 0 and ended in second 1.
        lookups.remember_wrong("key", at(0));
        assert!(lookups.allows("key", "203.0.113.2", at(1)));

        assert!(lookups.stop(at(1)));
        assert!(!lookups.stop(at(1)), "the second stop of one second");
        assert!(!lookups.allows("other", "203.0.113.2", at(1)));
        assert!(lookups.allows("other", "203.0.113.2", at(2)));
    }
}
