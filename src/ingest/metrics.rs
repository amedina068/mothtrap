//! The counters that `/healthz` reports. `docs/ingest-health.md` describes
//! the JSON.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

/// A counter with a total and a count for the last 60 seconds.
#[derive(Default)]
pub struct Counter {
    total: AtomicU64,
    window: Mutex<Window>,
}

struct Window {
    buckets: [u64; 60],
    /// The Unix second of the newest bucket.
    second: i64,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            buckets: [0; 60],
            second: 0,
        }
    }
}

/// The index of the bucket of a Unix second.
fn bucket(second: i64) -> usize {
    // `rem_euclid` gives 0 to 59, so the conversion cannot fail.
    usize::try_from(second.rem_euclid(60)).unwrap_or_default()
}

impl Window {
    /// Clears the buckets of the seconds after `self.second` up to `now`.
    fn advance(&mut self, now: i64) {
        if now <= self.second {
            return;
        }
        let steps = (now - self.second).min(60);
        for step in 1..=steps {
            self.buckets[bucket(self.second + step)] = 0;
        }
        self.second = now;
    }
}

impl Counter {
    pub fn add(&self, count: u64, now: &DateTime<Utc>) {
        if count == 0 {
            return;
        }
        // A client report can give any quantity, so the counts saturate and never wrap.
        let _ = self.total.try_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
            Some(total.saturating_add(count))
        });
        let second = now.timestamp();
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        window.advance(second);
        let slot = &mut window.buckets[bucket(second)];
        *slot = slot.saturating_add(count);
    }

    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// The count of the last 60 seconds.
    pub fn last_minute(&self, now: &DateTime<Utc>) -> u64 {
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        window.advance(now.timestamp());
        window.buckets.iter().fold(0, |sum, count| sum.saturating_add(*count))
    }
}

/// Why the worker dropped an event. `/healthz` reports each reason in
/// `events_dropped_total`. Each dropped event counts one time, under one
/// reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// The spool record cannot be read.
    Damaged,
    /// The project was deleted after the handler accepted the event.
    NoProject,
    /// The event is not valid JSON or not an object.
    Invalid,
    /// The event stays larger than 1 MiB after the trim steps.
    TooLarge,
    /// The database refused the event: a value that a column cannot hold,
    /// or a constraint. The log line gives the reason.
    DbRefused,
    /// The database returned an unknown error for the event many times.
    /// The worker moved the event to the dead-letter folder.
    DbUnknown,
    /// The process stopped two times while the worker read the event. The worker moved the event
    /// to the dead-letter folder.
    Crashed,
    /// The project already has an event with this `event_id`.
    Duplicate,
}

impl Dropped {
    pub const ALL: [Dropped; 8] = [
        Dropped::Damaged,
        Dropped::NoProject,
        Dropped::Invalid,
        Dropped::TooLarge,
        Dropped::DbRefused,
        Dropped::DbUnknown,
        Dropped::Crashed,
        Dropped::Duplicate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Dropped::Damaged => "damaged",
            Dropped::NoProject => "no_project",
            Dropped::Invalid => "invalid",
            Dropped::TooLarge => "too_large",
            Dropped::DbRefused => "db_refused",
            Dropped::DbUnknown => "db_unknown",
            Dropped::Crashed => "crashed",
            Dropped::Duplicate => "duplicate",
        }
    }
}

/// The state of the worker.
#[derive(Default, Clone)]
pub struct WorkerState {
    /// The `received_at` of the oldest record that the worker did not write.
    pub oldest_pending: Option<DateTime<Utc>>,
    pub last_batch_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub batches: u64,
    /// True while the worker waits for the schema (a migration runs).
    pub waiting_for_schema: bool,
}

#[derive(Default)]
pub struct Metrics {
    /// The events that the HTTP handlers wrote to the spool.
    pub accepted: Counter,
    /// The events that the worker wrote to the database.
    pub processed: Counter,
    /// The events that the worker dropped, for all the reasons. Add to it
    /// with `drop_events`.
    pub dropped: Counter,
    /// The dropped events of each reason, in the order of `Dropped::ALL`.
    dropped_by: [Counter; Dropped::ALL.len()],
    /// The requests that got 429.
    pub rate_limited: Counter,
    /// The envelope items that the ingest accepts and drops: attachments,
    /// sessions, transactions and the other types that v0.1 does not use.
    pub items_dropped: Counter,
    /// The `quantity` sum of the `discarded_events` of the `client_report`
    /// items. The SDKs dropped these events before they sent them.
    pub client_discarded: Counter,
    /// The bytes that the handlers decompressed. `/healthz` does not report
    /// it. The tests use it to show that a refused request decodes nothing.
    pub decoded_bytes: Counter,
    pub worker: Mutex<WorkerState>,
}

impl Metrics {
    /// Counts dropped events one time, in `dropped` and under their reason.
    pub fn drop_events(&self, reason: Dropped, count: u64, now: &DateTime<Utc>) {
        self.dropped.add(count, now);
        self.dropped_by[reason as usize].add(count, now);
    }

    /// The dropped events of one reason since the start.
    pub fn dropped_total(&self, reason: Dropped) -> u64 {
        self.dropped_by[reason as usize].total()
    }

    pub fn set_worker(&self, change: impl FnOnce(&mut WorkerState)) {
        let mut state = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
    }

    /// The `ingest` object of `/healthz`.
    pub fn report(&self, now: &DateTime<Utc>, spool: &crate::ingest::pipeline::spool::Spool) -> Value {
        let worker = self.worker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let pending = spool.pending();
        let lag = match worker.oldest_pending {
            Some(oldest) if pending > 0 => ((*now - oldest).num_milliseconds().max(0) as f64) / 1000.0,
            _ => 0.0,
        };
        let counters = [
            ("accepted", &self.accepted),
            ("processed", &self.processed),
            ("dropped", &self.dropped),
            ("duplicates", &self.dropped_by[Dropped::Duplicate as usize]),
            ("rate_limited", &self.rate_limited),
            ("items_dropped", &self.items_dropped),
            ("client_discarded", &self.client_discarded),
        ];
        let last_minute: serde_json::Map<String, Value> = counters
            .iter()
            .map(|(name, counter)| (name.to_string(), json!(counter.last_minute(now))))
            .collect();
        let totals: serde_json::Map<String, Value> = counters
            .iter()
            .map(|(name, counter)| (name.to_string(), json!(counter.total())))
            .collect();
        let dropped_by: serde_json::Map<String, Value> = Dropped::ALL
            .iter()
            .map(|reason| (reason.as_str().to_owned(), json!(self.dropped_total(*reason))))
            .collect();
        json!({
            "spool": {
                "bytes": spool.size(),
                "max_bytes": spool.max_bytes(),
                "pending_events": pending,
                "full": spool.is_full(),
            },
            "last_minute": last_minute,
            "totals": totals,
            "events_dropped_total": dropped_by,
            "worker": {
                "status": if worker.waiting_for_schema { "waiting" } else { "running" },
                "lag_seconds": lag,
                "batches": worker.batches,
                "last_batch_at": worker.last_batch_at.map(|t| ingest_core::time::to_model(&t)),
                "last_error": worker.last_error,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_window_keeps_60_seconds() {
        let counter = Counter::default();
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        counter.add(3, &t0);
        counter.add(2, &(t0 + chrono::Duration::seconds(30)));
        assert_eq!(counter.last_minute(&(t0 + chrono::Duration::seconds(30))), 5);
        assert_eq!(counter.last_minute(&(t0 + chrono::Duration::seconds(60))), 2);
        assert_eq!(counter.last_minute(&(t0 + chrono::Duration::seconds(200))), 0);
        assert_eq!(counter.total(), 5);
    }

    #[test]
    fn a_counter_saturates() {
        let counter = Counter::default();
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        counter.add(u64::MAX, &t0);
        counter.add(u64::MAX, &t0);
        counter.add(1, &(t0 + chrono::Duration::seconds(1)));
        assert_eq!(counter.total(), u64::MAX);
        assert_eq!(counter.last_minute(&(t0 + chrono::Duration::seconds(1))), u64::MAX);
    }

    #[test]
    fn a_dropped_event_counts_one_time_under_its_reason() {
        let metrics = Metrics::default();
        let now = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        metrics.drop_events(Dropped::Duplicate, 2, &now);
        metrics.drop_events(Dropped::DbRefused, 1, &now);
        assert_eq!(metrics.dropped.total(), 3);
        assert_eq!(metrics.dropped_total(Dropped::Duplicate), 2);
        assert_eq!(metrics.dropped_total(Dropped::DbRefused), 1);
        assert_eq!(metrics.dropped_total(Dropped::DbUnknown), 0);
        // The order of `ALL` is the order of the enum, so the index of a
        // reason is its place in `ALL`.
        for (index, reason) in Dropped::ALL.iter().enumerate() {
            assert_eq!(*reason as usize, index);
        }
    }
}
