//! The events that the ingest refused or dropped, for each project, hour and reason.
//!
//! A refusal adds to a counter in memory. The `ingest-counts` tick adds the counters to the table
//! `project_event_losses` every 2 seconds and at shutdown. Thus a storm of refused requests writes
//! at most one row for each project, hour and reason, not one row for each request. When the
//! database does not answer, the counters stay in memory and the next tick writes them.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};

use crate::ingest::store;

/// Why an event did not go into the database. The text is `project_event_losses.reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// Over the rate limit of the key.
    KeyLimit,
    /// Over the rate limit of the project.
    ProjectLimit,
    /// Over the limit of one client address of a browser key.
    AddressLimit,
    /// The server had too much work: the spool was full, or no decode slot was free.
    ServerBusy,
    /// Larger than the limit of the protocol.
    TooLarge,
    /// Not an event that the server can read.
    Invalid,
    /// The database or the disk did not store the event.
    NotStored,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::KeyLimit => "key_limit",
            Reason::ProjectLimit => "project_limit",
            Reason::AddressLimit => "address_limit",
            Reason::ServerBusy => "server_busy",
            Reason::TooLarge => "too_large",
            Reason::Invalid => "invalid",
            Reason::NotStored => "not_stored",
        }
    }
}

/// The project, the start of the hour in the database format, and the reason.
pub type Key = (i64, String, Reason);

#[derive(Default)]
pub struct Losses {
    counts: Mutex<BTreeMap<Key, i64>>,
}

impl Losses {
    /// Counts `count` lost events of a project.
    pub fn add(&self, project_id: i64, reason: Reason, count: usize, now: DateTime<Utc>) {
        if count == 0 {
            return;
        }
        let key = (project_id, ingest_core::time::hour_to_db(&now), reason);
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let total = counts.entry(key).or_default();
        *total = total.saturating_add(count);
    }

    /// Adds the counters to the database.
    pub async fn flush(&self) -> laravel::Result<()> {
        let counts = std::mem::take(&mut *self.counts.lock().unwrap_or_else(PoisonError::into_inner));
        if counts.is_empty() {
            return Ok(());
        }
        let written = store::write_losses(&counts).await;
        if written.is_err() {
            let mut newer = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
            for (key, count) in counts {
                let total = newer.entry(key).or_default();
                *total = total.saturating_add(count);
            }
        }
        written
    }
}
