//! The rate limits of the token routes (`/api/v1`, `/mcp` and `/mcp/admin`), in the memory of the
//! process.
//!
//! `laravel::rate_limit` and the `Throttle` middleware keep their counts in the default cache
//! store. The image uses the database cache store, so each request wrote one or two rows. On
//! Postgres, each commit waited behind the commits of the ingest. The framework has no setting for
//! the store of one limit, so these limits use this store. rustybar serves HTTP from one process,
//! so the counts of that process are the counts of the instance. A restart clears the counts.
//!
//! The algorithm is the one of `laravel::rate_limit` (GCRA): a key holds the time at which its
//! bucket is full again. A bucket holds `max` attempts and gets one back every `span / max`. A
//! request over the limit gets the same 429 as from `Throttle`: the message `Too Many Attempts.`
//! and the `Retry-After`, `X-RateLimit-Limit`, `X-RateLimit-Remaining` and `X-RateLimit-Reset`
//! headers.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use laravel::errors::Status;
use laravel::http::header::{HeaderMap, HeaderValue, RETRY_AFTER};

/// The most keys that the store keeps. At this number, it removes the keys with a full bucket. If
/// each key still has attempts in its bucket, the store keeps no new key until a key is full
/// again: the attempt of a new key is then not counted. The map never grows over this number.
const MAX_KEYS: usize = 10_000;

/// The shortest time between two sweeps of a full store. A sweep reads each key, so a flood of
/// new keys sweeps at most one time each second, not on each request.
const SWEEP_EVERY: u64 = NANOS_PER_SECOND;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// A number of attempts in a span of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalLimit {
    max: u32,
    span: u64,
}

impl LocalLimit {
    /// `max` attempts each minute. A `max` of 0 counts as 1.
    pub const fn per_minute(max: u32) -> Self {
        Self {
            max: if max == 0 { 1 } else { max },
            span: 60 * NANOS_PER_SECOND,
        }
    }

    pub const fn max(self) -> u32 {
        self.max
    }

    /// The nanoseconds that the bucket needs to get one attempt back.
    fn interval(self) -> u64 {
        (self.span / u64::from(self.max)).max(1)
    }

    /// The time at which the bucket is full again after one more attempt now.
    fn after_taking(self, stored: Option<u64>, now: u64) -> u64 {
        stored.unwrap_or(0).max(now).saturating_add(self.interval())
    }

    /// `Ok` when an attempt now is in the limit, else the nanoseconds until one is.
    fn decide(self, stored: Option<u64>, now: u64) -> Result<(), u64> {
        let full_at = self.after_taking(stored, now);
        let latest = now.saturating_add(self.span);

        if full_at <= latest {
            Ok(())
        } else {
            Err(full_at - latest)
        }
    }

    /// The attempts left in a bucket that is full again at `stored`.
    fn remaining(self, stored: Option<u64>, now: u64) -> u32 {
        let used = stored.unwrap_or(0).saturating_sub(now);
        let left = self.span.saturating_sub(used) / self.interval();

        u32::try_from(left).unwrap_or(u32::MAX).min(self.max)
    }
}

/// The attempts that a limit allows and the attempts left after a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalQuota {
    pub limit: u32,
    pub remaining: u32,
}

/// A request over a limit. It renders as the 429 of `laravel::rate_limit::TooManyAttempts`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Status)]
#[error("Too Many Attempts.")]
#[status(429)]
pub struct LocalTooManyAttempts {
    limit: u32,
    retry_after: Duration,
}

impl LocalTooManyAttempts {
    /// The headers of the 429, as `TooManyAttempts` gives them: `Retry-After` is the whole
    /// seconds until the next attempt (at least 1), and `X-RateLimit-Reset` is that time as a Unix
    /// timestamp.
    pub fn headers(&self) -> HeaderMap {
        let seconds = u64::try_from(self.retry_after.as_millis().div_ceil(1_000))
            .unwrap_or(u64::MAX)
            .max(1);
        let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or(0);

        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from(seconds));
        headers.insert("x-ratelimit-limit", HeaderValue::from(self.limit));
        headers.insert("x-ratelimit-remaining", HeaderValue::from(0));
        headers.insert("x-ratelimit-reset", HeaderValue::from(now.saturating_add(seconds)));
        headers
    }
}

/// Whether a request takes an attempt from the bucket.
#[derive(Clone, Copy)]
enum Take {
    /// Only when the attempt is in the limit.
    IfAllowed,
    /// Never: only check the limit.
    Never,
    /// Also when the attempt is over the limit.
    Always,
}

/// The buckets of the process. The app keeps one store in its container.
#[derive(Debug, Default)]
pub struct LocalRateLimits {
    buckets: Mutex<Buckets>,
}

/// The time at which each bucket is full again, and the time of the last sweep.
#[derive(Debug, Default)]
struct Buckets {
    full_at: HashMap<String, u64>,
    swept_at: Option<u64>,
}

impl Buckets {
    /// Makes room for a new key when the store is full: removes the full buckets, at most one time
    /// each `SWEEP_EVERY`. Returns whether a new key fits.
    fn room_for_new_key(&mut self, now: u64) -> bool {
        if self.full_at.len() < MAX_KEYS {
            return true;
        }

        let due = self
            .swept_at
            .is_none_or(|swept_at| now.saturating_sub(swept_at) >= SWEEP_EVERY);
        if due {
            self.full_at.retain(|_, full_at| *full_at > now);
            self.swept_at = Some(now);
        }

        self.full_at.len() < MAX_KEYS
    }
}

impl LocalRateLimits {
    /// Takes an attempt when it is in the limit, as `laravel::rate_limit::attempt`.
    pub fn attempt(&self, key: &str, limit: LocalLimit) -> Result<LocalQuota, LocalTooManyAttempts> {
        self.take(key, limit, Take::IfAllowed)
    }

    /// Checks the limit and takes no attempt, as `laravel::rate_limit::check`.
    pub fn check(&self, key: &str, limit: LocalLimit) -> Result<LocalQuota, LocalTooManyAttempts> {
        self.take(key, limit, Take::Never)
    }

    /// Takes an attempt, also over the limit, as `laravel::rate_limit::hit`.
    pub fn hit(&self, key: &str, limit: LocalLimit) {
        let _ = self.take(key, limit, Take::Always);
    }

    fn take(&self, key: &str, limit: LocalLimit, take: Take) -> Result<LocalQuota, LocalTooManyAttempts> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);

        buckets.take(key, limit, take, now())
    }
}

impl Buckets {
    fn take(&mut self, key: &str, limit: LocalLimit, take: Take, now: u64) -> Result<LocalQuota, LocalTooManyAttempts> {
        let stored = self.full_at.get(key).copied().filter(|full_at| *full_at > now);
        let decision = limit.decide(stored, now);
        let taken = match take {
            Take::IfAllowed => decision.is_ok(),
            Take::Never => false,
            Take::Always => true,
        };
        let full_at = if taken {
            let full_at = limit.after_taking(stored, now);
            if self.full_at.contains_key(key) || self.room_for_new_key(now) {
                self.full_at.insert(key.to_owned(), full_at);
            }
            Some(full_at)
        } else {
            stored
        };

        decision
            .map(|()| LocalQuota {
                limit: limit.max,
                remaining: limit.remaining(full_at, now),
            })
            .map_err(|wait| LocalTooManyAttempts {
                limit: limit.max,
                retry_after: Duration::from_nanos(wait),
            })
    }
}

/// The time of the app clock in nanoseconds since the Unix epoch. Tests can move it.
fn now() -> u64 {
    u64::try_from(laravel::now().timestamp().as_nanosecond()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = NANOS_PER_SECOND;

    /// Takes attempts at `now` until one is over the limit. Returns the count, the stored time and
    /// the wait.
    fn burst(limit: LocalLimit, mut stored: Option<u64>, now: u64) -> (u32, Option<u64>, u64) {
        let mut allowed = 0;
        loop {
            match limit.decide(stored, now) {
                Ok(()) => {
                    stored = Some(limit.after_taking(stored, now));
                    allowed += 1;
                }
                Err(wait) => return (allowed, stored, wait),
            }
        }
    }

    #[test]
    fn a_full_bucket_allows_the_limit_then_one_attempt_each_interval() {
        let limit = LocalLimit::per_minute(60);

        let (allowed, stored, wait) = burst(limit, None, 0);
        assert_eq!((allowed, wait), (60, SECOND));
        assert_eq!(limit.remaining(stored, 0), 0);

        let (allowed, stored, wait) = burst(limit, stored, SECOND);
        assert_eq!((allowed, wait), (1, SECOND));
        assert_eq!(limit.remaining(stored, 62 * SECOND), 60);
    }

    #[test]
    fn a_limit_that_does_not_divide_the_minute_allows_exactly_the_limit() {
        for max in [7, 120, 300] {
            assert_eq!(burst(LocalLimit::per_minute(max), None, 0).0, max, "per_minute({max})");
        }
    }

    #[test]
    fn a_full_store_never_grows_and_sweeps_at_most_one_time_each_second() {
        let limit = LocalLimit::per_minute(1);
        let mut buckets = Buckets::default();

        for n in 0..MAX_KEYS {
            assert!(buckets.take(&format!("key-{n}"), limit, Take::Always, 0).is_ok());
        }
        assert_eq!(buckets.full_at.len(), MAX_KEYS);

        // Each bucket is still in use: a new key is not kept, and the store does not grow.
        assert!(buckets.take("new", limit, Take::IfAllowed, SECOND).is_ok());
        assert_eq!(buckets.full_at.len(), MAX_KEYS);
        assert!(!buckets.full_at.contains_key("new"));
        assert_eq!(buckets.swept_at, Some(SECOND));

        // Within the second, no sweep runs again.
        buckets.take("other", limit, Take::Always, SECOND + 1).ok();
        assert_eq!(buckets.swept_at, Some(SECOND));

        // A known key still counts.
        assert!(buckets.take("key-1", limit, Take::IfAllowed, 2 * SECOND).is_err());

        // After the minute, the buckets are full again, and the next sweep removes them.
        assert!(buckets.take("new", limit, Take::IfAllowed, 61 * SECOND).is_ok());
        assert_eq!(buckets.full_at.len(), 1);
        assert!(buckets.full_at.contains_key("new"));
    }

    #[test]
    fn a_limit_of_zero_allows_one_attempt() {
        assert_eq!(LocalLimit::per_minute(0).max(), 1);
    }
}
