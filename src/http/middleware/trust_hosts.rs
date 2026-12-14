//! The hosts that the app answers for, as `TrustHosts` in the PHP app.
//!
//! The app answers only for the host of `APP_URL`, the loopback names (the health checks use
//! them) and the hosts in `TRUSTED_HOSTS`. A request with another host gets 400 and a help page.
//! The check is off when `APP_ENV=local`. It is on in the `testing` environment, as in the PHP app.
//!
//! The kernel applies the trusted proxies first, so the check also covers the `X-Forwarded-Host`
//! header of a trusted proxy.

use laravel::errors::Status;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;

const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// The global middleware that refuses an unknown host.
#[derive(Debug, Clone)]
pub struct TrustHosts {
    hosts: Vec<String>,
    enabled: bool,
}

/// A request for a host that the app does not answer for. The error page tells the user which
/// variable to set.
#[derive(Debug, thiserror::Error, Status)]
#[error("Bad Request")]
#[status(400)]
pub struct UntrustedHost {
    /// The host of the request, for example `192.168.1.50`.
    pub host: String,
    /// The origin of the request, for example `http://192.168.1.50:48500`.
    pub url: String,
}

impl TrustHosts {
    /// Trust the host of `app_url`, the loopback names and `extra`. When `enabled` is false, the
    /// middleware lets each request through.
    pub fn new(app_url: &str, extra: &[String], enabled: bool) -> Self {
        let mut hosts: Vec<String> = Vec::new();
        let candidates = std::iter::once(host_of(app_url))
            .chain(LOOPBACK)
            .chain(extra.iter().map(String::as_str));

        for host in candidates.map(str::to_ascii_lowercase) {
            if !host.is_empty() && !hosts.contains(&host) {
                hosts.push(host);
            }
        }

        Self { hosts, enabled }
    }

    /// Whether the app answers for `host`. Letter case does not matter.
    pub fn trusts(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();

        self.hosts.contains(&host)
    }
}

impl Middleware for TrustHosts {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if self.enabled {
            let host = request.host();

            if !self.trusts(&host) {
                return Err(UntrustedHost {
                    url: without_default_port(&request.origin()),
                    host: host.to_ascii_lowercase(),
                }
                .into());
            }
        }

        Ok(next.run(request).await)
    }
}

/// The host of a URL, without its scheme, port and path. The host of `http://[::1]:8000` is
/// `[::1]`.
fn host_of(url: &str) -> &str {
    let authority = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();

    match authority.strip_prefix('[') {
        Some(rest) => rest
            .split_once(']')
            .map_or(authority, |(ip, _)| &authority[..ip.len() + 2]),
        None => authority.split(':').next().unwrap_or_default(),
    }
}

/// The origin without `:80` for HTTP or `:443` for HTTPS, as the PHP help page shows it.
fn without_default_port(origin: &str) -> String {
    for (scheme, port) in [("http://", ":80"), ("https://", ":443")] {
        if origin.starts_with(scheme)
            && let Some(origin) = origin.strip_suffix(port)
        {
            return origin.to_owned();
        }
    }

    origin.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_url_the_loopback_names_and_the_extra_hosts_are_trusted() {
        let trust = TrustHosts::new("https://Errors.Example.com:8443/", &["192.168.1.50".to_owned()], true);

        for host in [
            "errors.example.com",
            "ERRORS.example.com",
            "localhost",
            "127.0.0.1",
            "[::1]",
            "192.168.1.50",
        ] {
            assert!(trust.trusts(host), "{host}");
        }

        for host in [
            "evil.example.com",
            "sub.errors.example.com",
            "example.com",
            "192.168.1.51",
        ] {
            assert!(!trust.trusts(host), "{host}");
        }
    }

    #[test]
    fn hosts_are_found_in_urls() {
        assert_eq!(host_of("https://example.com:8443/path"), "example.com");
        assert_eq!(host_of("http://[::1]:8000"), "[::1]");
        assert_eq!(host_of(""), "");
    }

    #[test]
    fn the_default_port_is_dropped() {
        assert_eq!(without_default_port("http://192.168.1.50:80"), "http://192.168.1.50");
        assert_eq!(without_default_port("https://192.168.1.50:443"), "https://192.168.1.50");
        assert_eq!(
            without_default_port("http://192.168.1.50:48500"),
            "http://192.168.1.50:48500"
        );
        assert_eq!(
            without_default_port("https://192.168.1.50:80"),
            "https://192.168.1.50:80"
        );
    }
}
