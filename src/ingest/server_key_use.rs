//! The `server_key_in_browser` refusals of the v1 route, in memory.
//!
//! The route records each refusal of a server key from a browser page (`record`). The
//! `ingest-keys` tick writes the last refusal of each key to the app cache (`flush`), at most one
//! time each minute for each key. The Keys page reads the cache
//! (`services::server_key_in_browser`). Thus a page that sends a server key on each view does not
//! write the cache on each request.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Duration, Utc};

use crate::services::server_key_in_browser::{self, BrowserUse};

/// The minimum time between two writes of the record of one key.
const WRITE_INTERVAL: Duration = Duration::seconds(60);

struct Seen {
    /// The stored value (the digest) of the key at the last refusal.
    stored: String,
    /// The time of the last refusal.
    last: DateTime<Utc>,
    /// The time of the last write, and the refusal time that it wrote.
    written: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

/// The last `server_key_in_browser` refusal of each key, by key id.
#[derive(Default)]
pub struct ServerKeyUse {
    seen: Mutex<HashMap<i64, Seen>>,
}

impl ServerKeyUse {
    /// Records a refusal of the key with the stored value `stored`.
    pub fn record(&self, key_id: i64, stored: &str, now: DateTime<Utc>) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.entry(key_id)
            .and_modify(|entry| {
                if entry.stored != stored {
                    // A rotated key: write the new value at the next flush.
                    stored.clone_into(&mut entry.stored);
                    entry.written = None;
                }
                entry.last = entry.last.max(now);
            })
            .or_insert_with(|| Seen {
                stored: stored.to_owned(),
                last: now,
                written: None,
            });
    }

    /// The records to write now: each key with a refusal after its last write, when the last
    /// write is at least one minute old.
    pub fn due(&self, now: DateTime<Utc>) -> Vec<(i64, BrowserUse)> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let mut due: Vec<(i64, BrowserUse)> = seen
            .iter()
            .filter(|(_, entry)| match entry.written {
                None => true,
                // The record has whole seconds.
                Some((at, value)) => entry.last.timestamp() > value.timestamp() && now - at >= WRITE_INTERVAL,
            })
            .map(|(id, entry)| {
                let record = BrowserUse {
                    key: entry.stored.clone(),
                    at: entry.last.timestamp(),
                };
                (*id, record)
            })
            .collect();
        due.sort_by_key(|(id, _)| *id);
        due
    }

    /// Notes that the cache has the record of the key with the refusal time `at`.
    fn written(&self, key_id: i64, at: i64, now: DateTime<Utc>) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = seen.get_mut(&key_id)
            && let Some(value) = DateTime::from_timestamp(at, 0)
        {
            entry.written = Some((now, value));
        }
    }

    /// Writes the due records to the app cache. Returns the number of records that it wrote.
    pub async fn flush(&self, now: DateTime<Utc>) -> laravel::Result<usize> {
        let due = self.due(now);
        for (key_id, record) in &due {
            server_key_in_browser::put(*key_id, record).await?;
            self.written(*key_id, record.at, now);
        }
        Ok(due.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_797_069_600 + seconds, 0).unwrap()
    }

    fn times(due: &[(i64, BrowserUse)]) -> Vec<(i64, i64)> {
        due.iter()
            .map(|(id, record)| (*id, record.at - at(0).timestamp()))
            .collect()
    }

    #[test]
    fn the_record_of_a_key_is_due_at_most_one_time_each_minute() {
        let uses = ServerKeyUse::default();
        assert_eq!(times(&uses.due(at(0))), []);

        uses.record(7, "rbs_abcd:sha256:one", at(0));
        assert_eq!(times(&uses.due(at(0))), [(7, 0)]);
        uses.written(7, at(0).timestamp(), at(0));
        assert_eq!(times(&uses.due(at(0))), []);

        // A new refusal 10 seconds later waits for the minute.
        uses.record(7, "rbs_abcd:sha256:one", at(10));
        assert_eq!(times(&uses.due(at(30))), []);
        assert_eq!(times(&uses.due(at(60))), [(7, 10)]);
        uses.written(7, at(10).timestamp(), at(60));

        // With no new refusal, nothing is due.
        assert_eq!(times(&uses.due(at(300))), []);

        // Another key has its own minute.
        uses.record(8, "rbs_ef01:sha256:two", at(61));
        assert_eq!(times(&uses.due(at(61))), [(8, 61)]);
    }

    #[test]
    fn a_refusal_with_a_part_of_a_second_is_written_one_time() {
        let uses = ServerKeyUse::default();
        uses.record(7, "rbs_abcd:sha256:one", at(0) + Duration::milliseconds(500));
        assert_eq!(times(&uses.due(at(1))), [(7, 0)]);
        uses.written(7, at(0).timestamp(), at(1));
        assert_eq!(times(&uses.due(at(300))), []);
    }

    #[test]
    fn a_rotated_key_is_due_at_once() {
        let uses = ServerKeyUse::default();
        uses.record(7, "rbs_abcd:sha256:one", at(0));
        uses.written(7, at(0).timestamp(), at(0));

        uses.record(7, "rbs_ef01:sha256:two", at(5));
        let due = uses.due(at(5));
        assert_eq!(times(&due), [(7, 5)]);
        assert_eq!(due[0].1.key, "rbs_ef01:sha256:two");
    }

    #[test]
    fn an_older_refusal_does_not_move_the_time_back() {
        let uses = ServerKeyUse::default();
        uses.record(7, "rbs_abcd:sha256:one", at(20));
        uses.record(7, "rbs_abcd:sha256:one", at(10));
        assert_eq!(times(&uses.due(at(20))), [(7, 20)]);
    }
}
