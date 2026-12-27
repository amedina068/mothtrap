//! The trust of the reverse proxy, for `doctor`.
//!
//! The app reads `X-Forwarded-For` only from the loopback and from `TRUSTED_PROXIES`. When a
//! proxy outside the container is not in `TRUSTED_PROXIES`, the app sees the address of the proxy
//! for each client, so each IP limit is one limit for all clients. The middleware
//! `http::middleware::record_untrusted_forward` keeps the last private address of such a proxy,
//! through [`ProxyTrust`], and `doctor` shows it.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};

use axum::extract::ConnectInfo;
use ipnet::IpNet;
use laravel::cache;
use laravel::http::HeaderMap;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::config::trust::Trust;

/// The cache key of the last private address of a proxy that the app does not trust. The key
/// `mothtrap:untrusted-forwarded-for` of v0.11 and older also held clients with no proxy.
pub const UNTRUSTED_FORWARD: &str = "mothtrap:untrusted-proxy";

/// The time that `doctor` shows a record, in seconds.
pub const RECENT_SECONDS: i64 = 24 * 60 * 60;

/// One write each minute is enough for `doctor`.
const WRITE_EVERY_SECONDS: i64 = 60;

/// The private address of a proxy that the app does not trust, and the Unix time of its last
/// request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UntrustedForward {
    pub address: String,
    pub at: i64,
}

/// The record of the untrusted private addresses of this process. The app keeps one in its
/// container. It writes the cache at most one time each minute for one address, so most requests
/// write nothing.
#[derive(Debug, Default)]
pub struct ProxyTrust {
    last_write: Mutex<Option<(IpAddr, i64)>>,
}

impl ProxyTrust {
    /// Records a request of `peer` at the Unix time `now`, when the last record is for another
    /// address or is a minute old. A cache error does not fail the request: the log keeps it.
    pub async fn record(&self, peer: IpAddr, now: i64) {
        if !self.should_write(peer, now) {
            return;
        }

        let record = UntrustedForward {
            address: peer.to_string(),
            at: now,
        };

        if let Err(error) = cache::put(UNTRUSTED_FORWARD, record, 1.day()).await {
            tracing::debug!(
                error = %format_args!("{error:#}"),
                "The app cannot record the request from an untrusted private address."
            );
        }
    }

    fn should_write(&self, peer: IpAddr, now: i64) -> bool {
        let mut last = self.last_write.lock().unwrap_or_else(PoisonError::into_inner);
        let due = match *last {
            Some((address, at)) => address != peer || now - at >= WRITE_EVERY_SECONDS,
            None => true,
        };
        if due {
            *last = Some((peer, now));
        }

        due
    }
}

/// The headers that proxies add and that the framework does not remove. A browser or an SDK sends
/// none of them.
const PROXY_HEADERS: [&str; 4] = ["via", "x-real-ip", "x-forwarded-server", "x-forwarded-scheme"];

/// The address of the connection when a proxy that `TRUSTED_PROXIES` does not hold sent the
/// request. A proxy on the host reaches the container from the gateway of the Docker network, a
/// private address.
///
/// A client on the host or on the private network comes from the same addresses, and it is not a
/// problem. Thus the request must also show that it went through a proxy, see
/// [`went_through_a_proxy`].
pub fn untrusted_sender(request: &Request) -> Option<IpAddr> {
    let peer = request.extension::<ConnectInfo<SocketAddr>>()?.0.ip().to_canonical();

    (request.ip() == peer
        && is_private(peer)
        && went_through_a_proxy(request.headers(), &laravel::config().app.url)
        && !is_trusted(peer, &laravel::config().section::<Trust>().proxies()))
    .then_some(peer)
}

/// Whether a proxy sent the request. The framework removes `X-Forwarded-For` of an untrusted
/// address before any middleware runs, so this function reads two other signs:
///
/// - A header of [`PROXY_HEADERS`].
/// - The host of an https `APP_URL`. The app itself serves only http, so something in front of it
///   ended the TLS connection.
///
/// A proxy with an http `APP_URL` that adds no header of the list stays unknown.
fn went_through_a_proxy(headers: &HeaderMap, app_url: &str) -> bool {
    if PROXY_HEADERS.iter().any(|name| headers.contains_key(*name)) {
        return true;
    }

    let Some(public) = app_url.strip_prefix("https://") else {
        return false;
    };
    let public = public.split('/').next().unwrap_or_default();
    let host = headers
        .get("host")
        .and_then(|host| host.to_str().ok())
        .unwrap_or_default();

    !public.is_empty() && host_name(host).eq_ignore_ascii_case(host_name(public))
}

/// The host with no port. An IPv6 address keeps its brackets.
fn host_name(authority: &str) -> &str {
    match authority.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => host,
        _ => authority,
    }
}

/// Whether the framework trusts `ip` with these entries of `TRUSTED_PROXIES`: an address, a
/// network such as `172.18.0.0/16`, or `*`. With an entry that is not valid, the framework trusts
/// only the loopback, so this function returns false.
fn is_trusted(ip: IpAddr, proxies: &[String]) -> bool {
    let mut networks = Vec::with_capacity(proxies.len());
    for proxy in proxies.iter().map(|proxy| proxy.trim()) {
        if proxy == "*" {
            return true;
        }
        match proxy
            .parse::<IpNet>()
            .or_else(|_| proxy.parse::<IpAddr>().map(IpNet::from))
        {
            Ok(network) => networks.push(network),
            Err(_) => return false,
        }
    }

    networks.iter().any(|network| network.contains(&ip))
}

/// A private IPv4 network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10`) or
/// an IPv6 unique local address (`fc00::/7`). The loopback is the bundled Caddy, which the app
/// trusts.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64),
        IpAddr::V6(ip) => (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// The last record, when it is less than one day old.
pub async fn recent() -> Option<UntrustedForward> {
    let record: UntrustedForward = cache::get(UNTRUSTED_FORWARD).await.ok().flatten()?;
    let age = laravel::now().timestamp().as_second() - record.at;

    (0..RECENT_SECONDS).contains(&age).then_some(record)
}

#[cfg(test)]
mod tests {
    use laravel::http::HeaderMap;

    use super::{ProxyTrust, is_private, is_trusted, went_through_a_proxy};

    #[test]
    fn the_host_of_an_https_app_url_is_a_sign_of_a_proxy() {
        for (host, app_url, expected) in [
            ("errors.example.com", "https://errors.example.com", true),
            ("Errors.example.com:443", "https://errors.example.com/", true),
            ("errors.example.com", "https://errors.example.com:8443", true),
            ("localhost:8080", "https://errors.example.com", false),
            ("[::1]:8080", "https://errors.example.com", false),
            ("192.168.1.5:8080", "http://192.168.1.5:8080", false),
            ("", "https://", false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("host", host.parse().unwrap());

            assert_eq!(went_through_a_proxy(&headers, app_url), expected, "{host} {app_url}");
        }
    }

    #[test]
    fn the_addresses_and_the_networks_of_trusted_proxies_are_trusted() {
        let proxies = [
            "172.17.0.1".to_owned(),
            " 172.18.0.0/16".to_owned(),
            "fd00::/8".to_owned(),
        ];

        for ip in ["172.17.0.1", "172.18.0.77", "fd00::5"] {
            assert!(is_trusted(ip.parse().unwrap(), &proxies), "{ip}");
        }
        for ip in ["172.17.0.2", "172.19.0.1", "10.0.0.1"] {
            assert!(!is_trusted(ip.parse().unwrap(), &proxies), "{ip}");
        }
        assert!(is_trusted("10.0.0.1".parse().unwrap(), &["*".to_owned()]));
        assert!(!is_trusted("10.0.0.1".parse().unwrap(), &[]));
        // An entry that is not valid makes the framework trust only the loopback.
        assert!(!is_trusted(
            "172.17.0.1".parse().unwrap(),
            &["172.17.0.1".to_owned(), "nonsense".to_owned()]
        ));
    }

    #[test]
    fn one_address_writes_at_most_one_time_each_minute() {
        let trust = ProxyTrust::default();
        let first = "172.18.0.1".parse().unwrap();
        let second = "172.18.0.2".parse().unwrap();

        assert!(trust.should_write(first, 100));
        assert!(!trust.should_write(first, 159));
        assert!(trust.should_write(second, 159));
        assert!(trust.should_write(first, 160));
        assert!(trust.should_write(first, 220));
    }

    #[test]
    fn the_private_networks_are_private() {
        for ip in ["10.1.2.3", "172.18.0.1", "192.168.1.5", "100.64.0.1", "fd00::1"] {
            assert!(is_private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["127.0.0.1", "203.0.113.10", "100.128.0.1", "::1", "2001:db8::1"] {
            assert!(!is_private(ip.parse().unwrap()), "{ip}");
        }
    }
}
