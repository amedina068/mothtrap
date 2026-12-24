//! The ids of the events that the worker counted in the last two minutes.
//!
//! An SDK that gets no answer sends its batch again, with the same ids. A stored event has a row, so
//! the database finds the second one. An event that was only counted has no row. The worker finds it
//! here, so a retry does not change a counter.
//!
//! The memory has a hash of 8 bytes for each id, of the newest minute and of the minute before it. It
//! has a limit for each project and for all projects. Over a limit, the worker does not remember an
//! id, and a retry of that event counts two times. The memory is empty after a restart.

use std::collections::{HashMap, HashSet};

use crate::ingest::pipeline::worker::id_hash;
use crate::ingest::store::{NewEvent, clock_went_back};

/// The most ids of one minute.
const MAX_IDS: usize = 250_000;
/// The most ids of one project in one minute.
const MAX_PROJECT_IDS: usize = 50_000;

#[derive(Default)]
struct Minute {
    projects: HashMap<i64, HashSet<u64>>,
    count: usize,
}

impl Minute {
    fn has(&self, project_id: i64, id: u64) -> bool {
        self.projects.get(&project_id).is_some_and(|ids| ids.contains(&id))
    }

    fn add(&mut self, project_id: i64, id: u64) {
        let ids = self.projects.entry(project_id).or_default();
        if self.count < MAX_IDS && ids.len() < MAX_PROJECT_IDS && ids.insert(id) {
            self.count += 1;
        }
    }
}

#[derive(Default)]
pub struct RecentIds {
    /// The newest minute of a record, as the first 16 characters of a database time.
    minute: String,
    newest: Minute,
    before: Minute,
}

impl RecentIds {
    /// Sets on each event which of its ids the worker counted before, in an older batch or earlier in
    /// this one. It keeps nothing: the batch can fail.
    pub fn mark(&self, events: &mut [NewEvent]) {
        let mut batch: HashSet<(i64, u64)> = HashSet::new();
        for event in events {
            let project_id = event.project_id;
            let mut known = |id: u64| {
                !batch.insert((project_id, id)) || self.newest.has(project_id, id) || self.before.has(project_id, id)
            };
            event.known = known(id_hash(&event.event_id));
            event.known_others = event.others.iter().filter(|id| known(**id)).count();
        }
    }

    /// Remembers the ids of the events of a batch that committed. A project with no limit for each
    /// issue stores each event, so the database finds its retries.
    pub fn remember(&mut self, events: &[NewEvent]) {
        for event in events.iter().filter(|event| event.issue_limit.is_some()) {
            let minute = event.received_at.get(..16).unwrap_or_default();
            if minute > self.minute.as_str() {
                minute.clone_into(&mut self.minute);
                self.before = std::mem::take(&mut self.newest);
            } else if clock_went_back(minute, &self.minute) {
                minute.clone_into(&mut self.minute);
                self.newest = Minute::default();
                self.before = Minute::default();
            }
            self.newest.add(event.project_id, id_hash(&event.event_id));
            for id in &event.others {
                self.newest.add(event.project_id, *id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::store::tests::event;

    fn event_of(project_id: i64, minute: u32, id: u128, others: &[u64]) -> NewEvent {
        NewEvent {
            project_id,
            event_id: uuid::Uuid::from_u128(id).to_string(),
            received_at: format!("2026-12-23 10:{minute:02}:00"),
            others: others.to_vec(),
            issue_limit: Some(5),
            ..event(None, None)
        }
    }

    fn marks(ids: &RecentIds, events: &mut [NewEvent]) -> Vec<(bool, usize)> {
        ids.mark(events);
        events.iter().map(|event| (event.known, event.known_others)).collect()
    }

    #[test]
    fn an_id_is_known_in_its_batch_and_for_two_minutes() {
        let mut ids = RecentIds::default();
        let mut batch = [
            event_of(1, 0, 7, &[8, 9]),
            event_of(1, 0, 8, &[]),
            event_of(2, 0, 7, &[]),
        ];
        for _ in 0..2 {
            // A batch that failed comes again, and nothing is known.
            assert_eq!(marks(&ids, &mut batch), [(false, 0), (true, 0), (false, 0)]);
        }

        ids.remember(&batch);
        assert_eq!(marks(&ids, &mut batch), [(true, 2), (true, 0), (true, 0)]);

        ids.remember(&[event_of(1, 1, 100, &[])]);
        assert_eq!(marks(&ids, &mut batch)[0], (true, 2));
        ids.remember(&[event_of(1, 2, 101, &[])]);
        assert_eq!(marks(&ids, &mut batch)[0], (false, 0));
        // A late record of an old minute does not remove the newest ids.
        ids.remember(&[event_of(1, 0, 102, &[])]);
        assert_eq!(marks(&ids, &mut [event_of(1, 2, 101, &[])]), [(true, 0)]);
    }

    #[test]
    fn the_memory_has_a_limit_for_each_project_and_for_all() {
        let mut ids = RecentIds::default();
        let many: Vec<u64> = (1..=60_000).collect();
        for project_id in 1..=6 {
            ids.remember(&[event_of(project_id, 0, 0, &many)]);
        }
        assert_eq!(ids.newest.projects[&1].len(), MAX_PROJECT_IDS);
        assert_eq!(ids.newest.count, MAX_IDS);
        assert!(ids.newest.projects.get(&6).is_none_or(HashSet::is_empty));
    }
}
