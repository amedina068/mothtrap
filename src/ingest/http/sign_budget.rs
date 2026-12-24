//! The budget of the signature work: the CPU time that the events of one key can use in one clock
//! second (`batch::Signer`). Over the budget, an event gets no signature and takes a token the
//! usual way.
//!
//! The budget counts time, not bytes. Two events of 64 KiB can need 1 or 8 milliseconds: the cost
//! depends on the number of their values and on the PII rules that read them. A limit in bytes that
//! stops the slow events also stops a loop of normal events.
//!
//! The time is the CPU time of the thread. The time on the clock also has the work of the other
//! threads, so a busy server would stop the protection against a loop too soon.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};

#[derive(Default)]
struct Second {
    /// The clock second of `used`.
    at: i64,
    /// The time of each key.
    used: BTreeMap<i64, Duration>,
}

pub struct SignBudget {
    /// The time of one key in one second.
    each: Duration,
    second: Mutex<Second>,
}

impl SignBudget {
    pub fn new(each: Duration) -> Self {
        Self {
            each,
            second: Mutex::default(),
        }
    }

    /// Runs the work and takes its time from the budget of the key. `None` when the budget of this
    /// second is empty. The work that runs at that moment ends, so each decode slot of the project
    /// can go over the budget by one event.
    pub fn run<T>(&self, key_id: i64, now: DateTime<Utc>, work: impl FnOnce() -> T) -> Option<T> {
        if self.add(key_id, now, Duration::ZERO) >= self.each {
            return None;
        }
        let start = thread_time();
        let result = work();
        self.add(key_id, now, thread_time().saturating_sub(start));
        Some(result)
    }

    /// Adds the time to the key, and returns the time that the key used in the second of `now`.
    fn add(&self, key_id: i64, now: DateTime<Utc>, time: Duration) -> Duration {
        let mut second = self.second.lock().unwrap_or_else(PoisonError::into_inner);
        if second.at != now.timestamp() {
            second.at = now.timestamp();
            second.used.clear();
        }
        let used = second.used.entry(key_id).or_default();
        *used += time;
        *used
    }
}

/// The CPU time of this thread.
#[cfg(unix)]
fn thread_time() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::try_from(time).unwrap_or_default()
}

/// The time on the clock, for a system with no CPU clock of a thread.
#[cfg(not(unix))]
fn thread_time() -> Duration {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    /// Uses the CPU for some time.
    fn work() {
        let start = thread_time();
        while thread_time().saturating_sub(start) < Duration::from_millis(3) {
            std::hint::spin_loop();
        }
    }

    #[test]
    fn a_key_uses_its_budget_in_each_second() {
        let budget = SignBudget::new(Duration::from_millis(10));
        let at = |second: i64| Utc.timestamp_opt(1_797_069_600 + second, 0).unwrap();
        let runs = |key_id, second| {
            (0..20)
                .filter(|_| budget.run(key_id, at(second), work).is_some())
                .count()
        };

        assert!((1..=4).contains(&runs(1, 0)));
        assert_eq!(runs(1, 0), 0, "the budget is empty");
        assert!(runs(2, 0) > 0, "another key has its own budget");
        assert!(runs(1, 1) > 0, "each second has a new budget");
        // The clock goes back.
        assert!(runs(1, -3600) > 0);
    }

    #[cfg(unix)]
    #[expect(clippy::disallowed_methods, reason = "the test has no Tokio runtime")]
    #[test]
    fn a_wait_does_not_use_the_budget() {
        let budget = SignBudget::new(Duration::from_millis(10));
        for _ in 0..3 {
            let wait = || std::thread::sleep(Duration::from_millis(20));
            assert!(budget.run(1, Utc.timestamp_opt(0, 0).unwrap(), wait).is_some());
        }
    }
}
