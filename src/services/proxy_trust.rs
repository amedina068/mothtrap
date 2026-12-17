//! The trust of the reverse proxy, for `doctor`.
//!
//! The app reads `X-Forwarded-For` only from the loopback and from `TRUSTED_PROXIES`. When a
//! proxy outside the container is not in `TRUSTED_PROXIES`, the app sees the address of the proxy
//! for each client, so each IP limit is one limit for all clients. The middleware
//! `record_untrusted_forward` keeps the last private address that the app does not trust, and
//! `doctor` shows it.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};

use axum::extract::ConnectInfo;
use laravel::cache;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// The cache key of the last private address that the app does not trust.
pub const UNTRUSTED_FORWARD: &str = "rustybar:untrusted-forwarded-for";

/// The time that `doctor` shows a record, in seconds.
pub const RECENT_SECONDS: i64 = 24 * 60 * 60;

/// One write each minute is enough for `doctor`.
const WRITE_EVERY_SECONDS: i64 = 60;

/// The last record of this process, so that most requests write nothing.
static LAST_WRITE: Mutex<Option<(IpAddr, i64)>> = Mutex::new(None);

/// A private address that the app does not trust, and the Unix time of its last request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UntrustedForward {
    pub address: String,
    pub at: i64,
}

/// Records the address of a request from a private address that the app does not trust as a
/// proxy. A cache error does not change the answer.
#[middleware]
pub async fn record_untrusted_forward(request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(peer) = untrusted_sender(&request) {
        let now = laravel::now().timestamp().as_second();

        if should_write(peer, now)
            && let Err(error) = cache::put(
                UNTRUSTED_FORWARD,
                UntrustedForward {
                    address: peer.to_string(),
                    at: now,
                },
                1.day(),
            )
            .await
        {
            tracing::debug!(error = %format_args!("{error:#}"), "The app cannot record the request from an untrusted private address.");
        }
    }

    Ok(next.run(request).await)
}

/// The address of the connection when it is a private address and the app did not take a client
/// address from it. The framework removes `X-Forwarded-For` of an untrusted address before any
/// middleware runs, so the app cannot see the header itself. A proxy on the host reaches the
/// container from the gateway of the Docker network, a private address.
fn untrusted_sender(request: &Request) -> Option<IpAddr> {
    let peer = request.extension::<ConnectInfo<SocketAddr>>()?.0.ip().to_canonical();

    (request.ip() == peer && is_private(peer)).then_some(peer)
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

fn should_write(peer: IpAddr, now: i64) -> bool {
    let mut last = LAST_WRITE.lock().unwrap_or_else(PoisonError::into_inner);
    let due = match *last {
        Some((address, at)) => address != peer || now - at >= WRITE_EVERY_SECONDS,
        None => true,
    };
    if due {
        *last = Some((peer, now));
    }

    due
}

/// The last record, when it is less than one day old.
pub async fn recent() -> Option<UntrustedForward> {
    let record: UntrustedForward = cache::get(UNTRUSTED_FORWARD).await.ok().flatten()?;
    let age = laravel::now().timestamp().as_second() - record.at;

    (0..RECENT_SECONDS).contains(&age).then_some(record)
}

#[cfg(test)]
mod tests {
    use super::is_private;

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
