//! The rate limits: a token bucket for each key and for each project. The
//! limit is `rate_limit_per_minute` of `project_keys` and of `projects`.
//! Null means no limit. A bucket holds at most one minute of events and
//! fills at `limit / 60` events each second.
//!
//! When the key and the project have no limit, the handlers use the default
//! of the ingest (`RUSTYBAR_DEFAULT_RATE_LIMIT`) for the project.
//!
//! `FailureLimiter` counts the requests with a key that is not valid, for
//! each client IP address. Over its limit, an address gets 429 before the
//! ingest reads or decodes more of its requests.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Key,
    Project,
}

impl Scope {
    /// The scope name of `X-Sentry-Rate-Limits`.
    pub fn sentry_name(self) -> &'static str {
        match self {
            Scope::Key => "key",
            Scope::Project => "project",
        }
    }
}

/// The answer when a request is over a limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limited {
    pub scope: Scope,
    /// The seconds until the bucket has the tokens for the request.
    pub retry_after: u64,
    /// The limit for each minute.
    pub limit: i64,
    /// The whole tokens in the bucket now.
    pub remaining: u64,
}

struct Bucket {
    tokens: f64,
    updated: DateTime<Utc>,
}

#[derive(Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<(Scope, i64), Bucket>>,
}

impl RateLimiter {
    /// Takes `count` tokens from the key bucket and from the project bucket.
    /// It takes nothing when one of the two buckets does not have the
    /// tokens.
    pub fn check(
        &self,
        key: (i64, Option<i64>),
        project: (i64, Option<i64>),
        count: u32,
        now: DateTime<Utc>,
    ) -> Result<(), Limited> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = f64::from(count);
        let checks = [(Scope::Key, key), (Scope::Project, project)];

        for (scope, (id, limit)) in checks {
            let Some(limit) = limit else { continue };
            if limit <= 0 {
                return Err(Limited {
                    scope,
                    retry_after: 60,
                    limit,
                    remaining: 0,
                });
            }
            let bucket = refill(&mut buckets, scope, id, limit, now);
            if bucket.tokens < wanted {
                let rate = limit as f64 / 60.0;
                return Err(Limited {
                    scope,
                    retry_after: whole_seconds((wanted - bucket.tokens) / rate),
                    limit,
                    remaining: saturating_u64(bucket.tokens.floor()),
                });
            }
        }

        for (scope, (id, limit)) in checks {
            if limit.is_some()
                && let Some(bucket) = buckets.get_mut(&(scope, id))
            {
                bucket.tokens -= wanted;
            }
        }
        Ok(())
    }
}

/// Rounds the seconds up to a whole number, with a minimum of 1 second.
fn whole_seconds(seconds: f64) -> u64 {
    saturating_u64(seconds.ceil().max(1.0))
}

/// Converts a whole number of tokens or seconds to `u64`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the callers give a whole number, and `as` saturates a value out of range"
)]
fn saturating_u64(value: f64) -> u64 {
    value as u64
}

fn refill(
    buckets: &mut HashMap<(Scope, i64), Bucket>,
    scope: Scope,
    id: i64,
    limit: i64,
    now: DateTime<Utc>,
) -> &mut Bucket {
    let bucket = buckets.entry((scope, id)).or_insert(Bucket {
        tokens: limit as f64,
        updated: now,
    });
    bucket.refill(limit as f64, now);
    bucket
}

impl Bucket {
    fn refill(&mut self, capacity: f64, now: DateTime<Utc>) {
        let elapsed = (now - self.updated).num_milliseconds().max(0) as f64 / 1000.0;
        self.tokens = (self.tokens + elapsed * capacity / 60.0).min(capacity);
        self.updated = now;
    }
}

/// The invalid-key requests that one client IP address can send each
/// minute.
pub const FAILURES_PER_MINUTE: i64 = 60;
/// The most addresses that the failure limiter keeps. Over this number, it
/// removes the addresses that have a full bucket.
const MAX_ADDRESSES: usize = 10_000;

/// A token bucket for each client IP address. Each request with a key that
/// is not valid takes one token.
pub struct FailureLimiter {
    per_minute: i64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl Default for FailureLimiter {
    fn default() -> Self {
        Self::new(FAILURES_PER_MINUTE)
    }
}

impl FailureLimiter {
    pub fn new(per_minute: i64) -> Self {
        Self {
            per_minute,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn capacity(&self) -> f64 {
        self.per_minute as f64
    }

    fn retry_after(&self, tokens: f64) -> u64 {
        whole_seconds((1.0 - tokens) * 60.0 / self.capacity())
    }

    /// Returns the seconds to wait when the address has no token. It takes
    /// no token.
    pub fn blocked(&self, address: &str, now: DateTime<Utc>) -> Option<u64> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let bucket = buckets.get_mut(address)?;
        bucket.refill(self.capacity(), now);
        (bucket.tokens < 1.0).then(|| self.retry_after(bucket.tokens))
    }

    /// Takes one token for a request with a key that is not valid. When
    /// the address has no token, it returns the seconds to wait.
    pub fn fail(&self, address: &str, now: DateTime<Utc>) -> Result<(), u64> {
        let capacity = self.capacity();
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= MAX_ADDRESSES && !buckets.contains_key(address) {
            buckets.retain(|_, bucket| {
                bucket.refill(capacity, now);
                bucket.tokens < capacity
            });
            if buckets.len() >= MAX_ADDRESSES {
                buckets.clear();
            }
        }
        let bucket = buckets.entry(address.to_string()).or_insert(Bucket {
            tokens: capacity,
            updated: now,
        });
        bucket.refill(capacity, now);
        if bucket.tokens < 1.0 {
            return Err(self.retry_after(bucket.tokens));
        }
        bucket.tokens -= 1.0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn t0() -> DateTime<Utc> {
        Utc.timestamp_opt(1_796_983_200, 0).unwrap()
    }

    #[test]
    fn no_limit_means_no_limit() {
        let limiter = RateLimiter::default();
        for _ in 0..1000 {
            limiter.check((1, None), (1, None), 1, t0()).unwrap();
        }
    }

    #[test]
    fn a_key_gets_its_limit_then_waits() {
        let limiter = RateLimiter::default();
        for _ in 0..60 {
            limiter.check((1, Some(60)), (1, None), 1, t0()).unwrap();
        }
        let limited = limiter
            .check((1, Some(60)), (1, None), 1, t0())
            .unwrap_err();
        assert_eq!(limited.scope, Scope::Key);
        assert_eq!(limited.retry_after, 1);
        assert_eq!(limited.remaining, 0);

        // One second later the bucket has one token.
        limiter
            .check((1, Some(60)), (1, None), 1, t0() + Duration::seconds(1))
            .unwrap();
        // Another key has its own bucket.
        limiter.check((2, Some(60)), (1, None), 1, t0()).unwrap();
    }

    #[test]
    fn the_project_limit_applies_to_all_its_keys() {
        let limiter = RateLimiter::default();
        limiter.check((1, None), (9, Some(2)), 1, t0()).unwrap();
        limiter.check((2, None), (9, Some(2)), 1, t0()).unwrap();
        let limited = limiter.check((3, None), (9, Some(2)), 1, t0()).unwrap_err();
        assert_eq!(limited.scope, Scope::Project);
        assert_eq!(limited.retry_after, 30);
    }

    #[test]
    fn an_address_gets_60_failures_each_minute() {
        let limiter = FailureLimiter::default();
        assert_eq!(limiter.blocked("203.0.113.7", t0()), None);
        for _ in 0..60 {
            limiter.fail("203.0.113.7", t0()).unwrap();
        }
        assert_eq!(limiter.blocked("203.0.113.7", t0()), Some(1));
        assert_eq!(limiter.fail("203.0.113.7", t0()), Err(1));
        assert_eq!(limiter.blocked("203.0.113.8", t0()), None);
        // One second later the address has one token.
        let later = t0() + Duration::seconds(1);
        assert_eq!(limiter.blocked("203.0.113.7", later), None);
        limiter.fail("203.0.113.7", later).unwrap();
        assert!(limiter.fail("203.0.113.7", later).is_err());
    }

    #[test]
    fn the_failure_limiter_forgets_idle_addresses() {
        let limiter = FailureLimiter::default();
        for index in 0..MAX_ADDRESSES {
            limiter
                .fail(&format!("10.0.{}.{}", index / 256, index % 256), t0())
                .unwrap();
        }
        let later = t0() + Duration::seconds(60);
        limiter.fail("203.0.113.7", later).unwrap();
        assert_eq!(limiter.buckets.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_refused_request_takes_no_token() {
        let limiter = RateLimiter::default();
        // The key has tokens, the project does not.
        limiter.check((1, Some(10)), (9, Some(1)), 1, t0()).unwrap();
        assert!(limiter.check((1, Some(10)), (9, Some(1)), 1, t0()).is_err());
        let buckets = limiter.buckets.lock().unwrap();
        assert_eq!(buckets[&(Scope::Key, 1)].tokens, 9.0);
    }
}
