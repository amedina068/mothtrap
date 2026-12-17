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
//! ingest reads or decodes more of its requests. An IPv6 address counts
//! with its /64 network, because one host can use all the addresses of
//! its /64.

use std::borrow::Cow;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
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
        over_limit(&mut buckets, checks, wanted, now)?;

        for (scope, (id, limit)) in checks {
            if limit.is_some()
                && let Some(bucket) = buckets.get_mut(&(scope, id))
            {
                bucket.tokens -= wanted;
            }
        }
        Ok(())
    }

    /// The same check as `check`, but it takes no token. The handlers use
    /// it before they read the body, so that a key over its limit gets 429
    /// before the read and the decode.
    pub fn peek(
        &self,
        key: (i64, Option<i64>),
        project: (i64, Option<i64>),
        count: u32,
        now: DateTime<Utc>,
    ) -> Result<(), Limited> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let checks = [(Scope::Key, key), (Scope::Project, project)];
        over_limit(&mut buckets, checks, f64::from(count), now)
    }
}

/// Refills the buckets of the checks, and returns the first limit that does
/// not have `wanted` tokens.
fn over_limit(
    buckets: &mut HashMap<(Scope, i64), Bucket>,
    checks: [(Scope, (i64, Option<i64>)); 2],
    wanted: f64,
    now: DateTime<Utc>,
) -> Result<(), Limited> {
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
        let bucket = refill(buckets, scope, id, limit, now);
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
    Ok(())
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
/// removes the addresses that have a full bucket. When that is not
/// sufficient, it removes the fullest buckets that are not blocked.
const MAX_ADDRESSES: usize = 10_000;
/// The part of `MAX_ADDRESSES` that one removal of the fullest buckets
/// frees, so that the next new addresses do not each scan the map.
const EVICT_PART: usize = 10;

/// The limiter key of a client address: an IPv6 address becomes its /64
/// network, and an IPv4 address in IPv6 form becomes the IPv4 address.
/// Text that is not an address stays the same.
fn address_key(address: &str) -> Cow<'_, str> {
    match address.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(ipv4) => Cow::Owned(ipv4.to_string()),
            None => {
                let network = u128::from(ip) & !((1u128 << 64) - 1);
                Cow::Owned(format!("{}/64", Ipv6Addr::from(network)))
            }
        },
        Ok(IpAddr::V4(_)) | Err(_) => Cow::Borrowed(address),
    }
}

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
        let address = address_key(address);
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let bucket = buckets.get_mut(address.as_ref())?;
        bucket.refill(self.capacity(), now);
        (bucket.tokens < 1.0).then(|| self.retry_after(bucket.tokens))
    }

    /// Takes one token for a request with a key that is not valid. When
    /// the address has no token, it returns the seconds to wait.
    ///
    /// A blocked address stays in the map. When the map is full of blocked
    /// addresses, a new address gets the wait of one token and is not kept.
    pub fn fail(&self, address: &str, now: DateTime<Utc>) -> Result<(), u64> {
        let capacity = self.capacity();
        let address = address_key(address);
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= MAX_ADDRESSES && !buckets.contains_key(address.as_ref()) {
            buckets.retain(|_, bucket| {
                bucket.refill(capacity, now);
                bucket.tokens < capacity
            });
            if buckets.len() >= MAX_ADDRESSES && !evict_fullest(&mut buckets) {
                return Err(self.retry_after(0.0));
            }
        }
        let bucket = buckets.entry(address.into_owned()).or_insert(Bucket {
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

/// Removes the fullest buckets that are not blocked: at most one part in
/// `EVICT_PART` of the map. A bucket with fewer tokens had more failures in
/// the last minute, so it stays. Returns false when every bucket is
/// blocked.
fn evict_fullest(buckets: &mut HashMap<String, Bucket>) -> bool {
    let mut open: Vec<(f64, String)> = buckets
        .iter()
        .filter(|(_, bucket)| bucket.tokens >= 1.0)
        .map(|(address, bucket)| (bucket.tokens, address.clone()))
        .collect();
    if open.is_empty() {
        return false;
    }
    open.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, address) in open.into_iter().take((MAX_ADDRESSES / EVICT_PART).max(1)) {
        buckets.remove(&address);
    }
    true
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
        let limited = limiter.check((1, Some(60)), (1, None), 1, t0()).unwrap_err();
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
    fn an_ipv6_network_shares_one_bucket() {
        let limiter = FailureLimiter::default();
        for index in 0..60 {
            limiter.fail(&format!("2001:db8:1:2::{index:x}"), t0()).unwrap();
        }
        // Another address of the same /64 is blocked.
        assert_eq!(limiter.blocked("2001:db8:1:2:ffff::1", t0()), Some(1));
        assert!(limiter.fail("2001:db8:1:2:aaaa::1", t0()).is_err());
        // Another /64 has its own bucket.
        assert_eq!(limiter.blocked("2001:db8:1:3::1", t0()), None);
        // An IPv4 address in IPv6 form is the IPv4 address.
        for _ in 0..60 {
            limiter.fail("::ffff:203.0.113.9", t0()).unwrap();
        }
        assert_eq!(limiter.blocked("203.0.113.9", t0()), Some(1));
        assert_eq!(address_key("unknown"), "unknown");
        assert_eq!(address_key("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::/64");
    }

    #[test]
    fn a_full_map_never_unblocks_an_address() {
        let limiter = FailureLimiter::new(1);
        let blocked = "198.51.100.1";
        limiter.fail(blocked, t0()).unwrap();
        assert!(limiter.blocked(blocked, t0()).is_some());
        // Fill the map with addresses that are all blocked.
        for index in 1..MAX_ADDRESSES {
            limiter
                .fail(&format!("10.0.{}.{}", index / 256, index % 256), t0())
                .unwrap();
        }
        assert_eq!(limiter.buckets.lock().unwrap().len(), MAX_ADDRESSES);
        // A new address gets 429 and is not kept. No address is unblocked.
        assert_eq!(limiter.fail("203.0.113.7", t0()), Err(60));
        assert_eq!(limiter.buckets.lock().unwrap().len(), MAX_ADDRESSES);
        assert!(limiter.blocked(blocked, t0()).is_some());
        assert_eq!(limiter.blocked("203.0.113.7", t0()), None);
    }

    #[test]
    fn a_full_map_removes_the_fullest_open_buckets() {
        let limiter = FailureLimiter::new(10);
        // One address uses all its tokens: it is blocked.
        let blocked = "198.51.100.1";
        for _ in 0..10 {
            limiter.fail(blocked, t0()).unwrap();
        }
        // The other addresses have one failure each: they are open.
        for index in 1..MAX_ADDRESSES {
            limiter
                .fail(&format!("10.0.{}.{}", index / 256, index % 256), t0())
                .unwrap();
        }
        limiter.fail("203.0.113.7", t0()).unwrap();
        let buckets = limiter.buckets.lock().unwrap();
        assert_eq!(buckets.len(), MAX_ADDRESSES - MAX_ADDRESSES / EVICT_PART + 1);
        assert!(buckets.contains_key(blocked));
        assert!(buckets.contains_key("203.0.113.7"));
    }

    #[test]
    fn peek_takes_no_token() {
        let limiter = RateLimiter::default();
        limiter.check((1, Some(2)), (9, None), 1, t0()).unwrap();
        for _ in 0..5 {
            limiter.peek((1, Some(2)), (9, None), 1, t0()).unwrap();
        }
        limiter.check((1, Some(2)), (9, None), 1, t0()).unwrap();
        let limited = limiter.peek((1, Some(2)), (9, None), 1, t0()).unwrap_err();
        assert_eq!(limited.scope, Scope::Key);
        assert_eq!(limited.retry_after, 30);
        assert_eq!(limited.remaining, 0);
        assert_eq!(limiter.check((1, Some(2)), (9, None), 1, t0()), Err(limited));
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
