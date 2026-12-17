//! The rate limits: a token bucket for each key and for each project. The
//! limit is `rate_limit_per_minute` of `project_keys` and of `projects`.
//! Null means no limit. A bucket holds at most one minute of events and
//! fills at `limit / 60` events each second.
//!
//! When the key and the project have no limit, the handlers use the default
//! of the ingest (`RUSTYBAR_DEFAULT_RATE_LIMIT`) for the project.
//!
//! The v1 route also has a bucket for each client address that sends with a
//! browser key (`RUSTYBAR_BROWSER_RATE_LIMIT`). A browser key is public, so
//! each person can use it. The address bucket stops one client before it
//! empties the buckets of the key and the project for all the other clients.
//!
//! The Sentry and the Rollbar routes take all the tokens of a request or
//! none (`check`). The v1 route takes as many tokens as the buckets have, up
//! to the events of the batch (`take`). Thus a batch of 100 events gets its
//! first events in when a bucket has fewer than 100 tokens.
//!
//! `FailureLimiter` counts the requests with a key that is not valid, for
//! each client IP address. Over its limit, an address gets 429 before the
//! ingest reads or decodes more of its requests.
//!
//! An IPv6 address counts with its /64 network in the two address limits,
//! because one host can use all the addresses of its /64.

use std::borrow::Cow;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Key,
    Project,
    /// The client address of a browser key (v1 route only).
    Address,
}

impl Scope {
    /// The scope name of `X-Sentry-Rate-Limits` and of `Rustybar-Rate-Limits`. The protocols
    /// have no scope for a client address. The address bucket limits one client of a key, so
    /// its name is `key`.
    pub fn name(self) -> &'static str {
        match self {
            Scope::Key | Scope::Address => "key",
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

/// The state of one bucket, for the `RateLimit-*` headers of the v1 route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub scope: Scope,
    /// The limit for each minute.
    pub limit: i64,
    /// The whole tokens in the bucket.
    pub remaining: u64,
    /// The seconds until the bucket has one token. It is 0 when the bucket has one token now.
    pub reset: u64,
}

impl Quota {
    fn new(scope: Scope, limit: i64, tokens: f64) -> Self {
        let rate = limit as f64 / 60.0;
        Self {
            scope,
            limit,
            remaining: saturating_u64(tokens.max(0.0).floor()),
            reset: if tokens >= 1.0 {
                0
            } else {
                whole_seconds((1.0 - tokens) / rate)
            },
        }
    }

    /// A limit of 0 or less: the bucket never has a token.
    fn closed(scope: Scope, limit: i64) -> Self {
        Self {
            scope,
            limit,
            remaining: 0,
            reset: 60,
        }
    }
}

/// The buckets of one v1 request.
#[derive(Debug, Clone, Copy)]
pub struct Limits<'a> {
    /// The id of the key and its limit.
    pub key: (i64, Option<i64>),
    /// The id of the project and its limit.
    pub project: (i64, Option<i64>),
    /// The client address and its limit for each minute. It is `None` for a server key, for a
    /// request with no known address, and when the limit is off.
    pub address: Option<(&'a str, i64)>,
}

struct Bucket {
    tokens: f64,
    updated: DateTime<Utc>,
}

#[derive(Default)]
struct Buckets {
    /// The buckets of the keys and the projects.
    ids: HashMap<(Scope, i64), Bucket>,
    /// The buckets of the client addresses of the browser keys, by `address_key`.
    addresses: HashMap<String, Bucket>,
}

#[derive(Default)]
pub struct RateLimiter {
    buckets: Mutex<Buckets>,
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
        over_limit(&mut buckets.ids, checks, wanted, now)?;

        for (scope, (id, limit)) in checks {
            if limit.is_some()
                && let Some(bucket) = buckets.ids.get_mut(&(scope, id))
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
        over_limit(&mut buckets.ids, checks, f64::from(count), now)
    }

    /// A partial take for the v1 route: it takes the same number of tokens from each bucket of
    /// `limits`. The number is the whole tokens of the emptiest bucket, at most `max`. It returns
    /// the number and the tightest bucket after the take. With no limit, the number is `max` and
    /// there is no bucket.
    ///
    /// When a bucket has no whole token, it takes nothing and returns that bucket. When more
    /// than one bucket is empty, it returns the bucket with the longest wait.
    pub fn take(&self, limits: &Limits<'_>, max: u32, now: DateTime<Utc>) -> Result<(u32, Option<Quota>), Quota> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(before) = tightest(&buckets.states(limits, now, true)) else {
            return Ok((max, None));
        };
        if before.remaining == 0 {
            return Err(before);
        }
        let count = u32::try_from(before.remaining.min(u64::from(max))).unwrap_or(max);
        buckets.subtract(limits, count);
        Ok((count, tightest(&buckets.states(limits, now, false))))
    }

    /// The tightest bucket of `limits` now, with no take. `None` when no bucket has a limit. A
    /// bucket with `remaining == 0` refuses the next event.
    pub fn quota(&self, limits: &Limits<'_>, now: DateTime<Utc>) -> Option<Quota> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        tightest(&buckets.states(limits, now, false))
    }
}

/// The bucket with the fewest whole tokens. Of two such buckets, the one with the longer wait.
/// Of two equal buckets, the first one: the key, then the project, then the address.
fn tightest(states: &[Quota]) -> Option<Quota> {
    states
        .iter()
        .copied()
        .min_by(|a, b| a.remaining.cmp(&b.remaining).then(b.reset.cmp(&a.reset)))
}

impl Buckets {
    /// Refills the buckets of `limits` and returns their state. A take (`keep`) adds a new
    /// address to the map. A peek does not: a new address has a full bucket.
    fn states(&mut self, limits: &Limits<'_>, now: DateTime<Utc>, keep: bool) -> Vec<Quota> {
        let mut states = Vec::with_capacity(3);
        for (scope, (id, limit)) in [(Scope::Key, limits.key), (Scope::Project, limits.project)] {
            let Some(limit) = limit else { continue };
            if limit <= 0 {
                states.push(Quota::closed(scope, limit));
                continue;
            }
            let tokens = refill(&mut self.ids, scope, id, limit, now).tokens;
            states.push(Quota::new(scope, limit, tokens));
        }
        if let Some((address, limit)) = limits.address
            && limit > 0
            && let Some(tokens) = self.address_tokens(address, limit, now, keep)
        {
            states.push(Quota::new(Scope::Address, limit, tokens));
        }
        states
    }

    /// The tokens of the bucket of a client address. When the map is full of blocked addresses,
    /// a new address gets no bucket (`None`): the key and the project limits still apply. Thus
    /// many blocked addresses cannot block the browser keys of all other clients.
    fn address_tokens(&mut self, address: &str, limit: i64, now: DateTime<Utc>, keep: bool) -> Option<f64> {
        let capacity = limit as f64;
        let address = address_key(address);
        if let Some(bucket) = self.addresses.get_mut(address.as_ref()) {
            bucket.refill(capacity, now);
            return Some(bucket.tokens);
        }
        if keep {
            if !make_room(&mut self.addresses, capacity, now) {
                return None;
            }
            self.addresses.insert(
                address.into_owned(),
                Bucket {
                    tokens: capacity,
                    updated: now,
                },
            );
        }
        Some(capacity)
    }

    /// Takes `count` tokens from each bucket of `limits` that has a limit.
    fn subtract(&mut self, limits: &Limits<'_>, count: u32) {
        let wanted = f64::from(count);
        for (scope, (id, limit)) in [(Scope::Key, limits.key), (Scope::Project, limits.project)] {
            if limit.is_some()
                && let Some(bucket) = self.ids.get_mut(&(scope, id))
            {
                bucket.tokens -= wanted;
            }
        }
        if let Some((address, _)) = limits.address
            && let Some(bucket) = self.addresses.get_mut(address_key(address).as_ref())
        {
            bucket.tokens -= wanted;
        }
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
        if !buckets.contains_key(address.as_ref()) && !make_room(&mut buckets, capacity, now) {
            return Err(self.retry_after(0.0));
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

/// Makes room for one more address when the map has `MAX_ADDRESSES` addresses. It removes the
/// full buckets first, then the fullest buckets that are not blocked. Returns false when each
/// bucket is blocked.
fn make_room(buckets: &mut HashMap<String, Bucket>, capacity: f64, now: DateTime<Utc>) -> bool {
    if buckets.len() < MAX_ADDRESSES {
        return true;
    }
    buckets.retain(|_, bucket| {
        bucket.refill(capacity, now);
        bucket.tokens < capacity
    });
    buckets.len() < MAX_ADDRESSES || evict_fullest(buckets)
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
        assert_eq!(buckets.ids[&(Scope::Key, 1)].tokens, 9.0);
    }

    fn limits(key: Option<i64>, project: Option<i64>) -> Limits<'static> {
        Limits {
            key: (1, key),
            project: (9, project),
            address: None,
        }
    }

    fn quota(scope: Scope, limit: i64, remaining: u64, reset: u64) -> Quota {
        Quota {
            scope,
            limit,
            remaining,
            reset,
        }
    }

    #[test]
    fn a_partial_take_takes_the_tokens_that_the_bucket_has() {
        let limiter = RateLimiter::default();
        let limits = limits(Some(60), None);

        // 100 events and 60 tokens: the first 60 fit.
        let (count, after) = limiter.take(&limits, 100, t0()).unwrap();
        assert_eq!(count, 60);
        assert_eq!(after, Some(quota(Scope::Key, 60, 0, 1)));
        // No token: nothing fits, and nothing is taken.
        assert_eq!(limiter.take(&limits, 1, t0()), Err(quota(Scope::Key, 60, 0, 1)));

        // 10 seconds later the bucket has 10 tokens.
        let later = t0() + Duration::seconds(10);
        assert_eq!(limiter.quota(&limits, later), Some(quota(Scope::Key, 60, 10, 0)));
        assert_eq!(
            limiter.take(&limits, 3, later),
            Ok((3, Some(quota(Scope::Key, 60, 7, 0))))
        );
        // A batch that fits takes only its own events.
        assert_eq!(
            limiter.take(&limits, 7, later),
            Ok((7, Some(quota(Scope::Key, 60, 0, 1))))
        );
    }

    #[test]
    fn a_partial_take_uses_the_tightest_bucket() {
        let limiter = RateLimiter::default();
        let limits = limits(Some(10), Some(5));

        assert_eq!(
            limiter.take(&limits, 3, t0()),
            Ok((3, Some(quota(Scope::Project, 5, 2, 0))))
        );
        // The project has 2 tokens, the key has 7: 2 events fit.
        assert_eq!(
            limiter.take(&limits, 5, t0()),
            Ok((2, Some(quota(Scope::Project, 5, 0, 12))))
        );
        // The same number of tokens left each bucket.
        assert_eq!(limiter.buckets.lock().unwrap().ids[&(Scope::Key, 1)].tokens, 5.0);
        assert_eq!(limiter.take(&limits, 1, t0()), Err(quota(Scope::Project, 5, 0, 12)));
    }

    #[test]
    fn an_empty_take_names_the_bucket_with_the_longest_wait() {
        let limiter = RateLimiter::default();
        // The key gets a token each second, the project each 10 seconds.
        let both = limits(Some(60), Some(6));
        limiter.take(&both, 6, t0()).unwrap();
        limiter.take(&limits(Some(60), None), 54, t0()).unwrap();

        assert_eq!(limiter.take(&both, 1, t0()), Err(quota(Scope::Project, 6, 0, 10)));
    }

    #[test]
    fn a_take_with_no_limit_takes_all_and_a_zero_limit_takes_none() {
        let limiter = RateLimiter::default();
        assert_eq!(limiter.take(&limits(None, None), 100, t0()), Ok((100, None)));
        assert_eq!(limiter.quota(&limits(None, None), t0()), None);
        assert_eq!(
            limiter.take(&limits(Some(0), None), 1, t0()),
            Err(quota(Scope::Key, 0, 0, 60))
        );
    }

    fn browser(address: &str, limit: i64) -> Limits<'_> {
        Limits {
            key: (1, None),
            project: (9, None),
            address: Some((address, limit)),
        }
    }

    #[test]
    fn a_browser_address_has_its_own_bucket() {
        let limiter = RateLimiter::default();

        assert_eq!(
            limiter.take(&browser("203.0.113.7", 5), 10, t0()),
            Ok((5, Some(quota(Scope::Address, 5, 0, 12))))
        );
        assert_eq!(
            limiter.take(&browser("203.0.113.7", 5), 1, t0()),
            Err(quota(Scope::Address, 5, 0, 12))
        );
        // Another address of the same key and project has its own bucket.
        assert_eq!(limiter.take(&browser("203.0.113.8", 5), 2, t0()).unwrap().0, 2);
        // An IPv4 address in IPv6 form is the IPv4 address.
        assert!(limiter.take(&browser("::ffff:203.0.113.7", 5), 1, t0()).is_err());
        // A request with no address bucket (a server key) is not limited by it.
        assert_eq!(limiter.take(&limits(None, None), 3, t0()), Ok((3, None)));
    }

    #[test]
    fn an_ipv6_network_shares_one_browser_bucket() {
        let limiter = RateLimiter::default();

        assert_eq!(limiter.take(&browser("2001:db8:1:2::1", 4), 4, t0()).unwrap().0, 4);
        // Another address of the same /64 has no token.
        assert_eq!(
            limiter.take(&browser("2001:db8:1:2:ffff::9", 4), 1, t0()),
            Err(quota(Scope::Address, 4, 0, 15))
        );
        // Another /64 has its own bucket.
        assert_eq!(limiter.take(&browser("2001:db8:1:3::1", 4), 4, t0()).unwrap().0, 4);
    }

    #[test]
    fn the_address_bucket_and_the_key_bucket_both_apply() {
        let limiter = RateLimiter::default();
        let both = |address| Limits {
            key: (1, Some(3)),
            project: (9, None),
            address: Some((address, 10)),
        };

        assert_eq!(
            limiter.take(&both("203.0.113.7"), 10, t0()),
            Ok((3, Some(quota(Scope::Key, 3, 0, 20))))
        );
        // The address bucket lost the same 3 tokens.
        assert_eq!(
            limiter.quota(&browser("203.0.113.7", 10), t0()),
            Some(quota(Scope::Address, 10, 7, 0))
        );
        // The key bucket is empty for each address.
        assert_eq!(
            limiter.take(&both("203.0.113.8"), 1, t0()),
            Err(quota(Scope::Key, 3, 0, 20))
        );
    }

    #[test]
    fn a_peek_keeps_no_new_address() {
        let limiter = RateLimiter::default();
        assert_eq!(
            limiter.quota(&browser("203.0.113.7", 5), t0()),
            Some(quota(Scope::Address, 5, 5, 0))
        );
        assert!(limiter.buckets.lock().unwrap().addresses.is_empty());
    }

    #[test]
    fn a_full_map_of_blocked_addresses_does_not_block_a_new_address() {
        let limiter = RateLimiter::default();
        for index in 0..MAX_ADDRESSES {
            let address = format!("10.0.{}.{}", index / 256, index % 256);
            limiter.take(&browser(&address, 1), 1, t0()).unwrap();
        }
        assert_eq!(limiter.buckets.lock().unwrap().addresses.len(), MAX_ADDRESSES);

        // The new address gets no bucket. The key and the project limits still apply.
        assert_eq!(limiter.take(&browser("203.0.113.7", 1), 5, t0()), Ok((5, None)));
        assert_eq!(limiter.buckets.lock().unwrap().addresses.len(), MAX_ADDRESSES);
        assert!(limiter.take(&browser("10.0.0.0", 1), 1, t0()).is_err());
    }
}
