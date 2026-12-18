//! The SSRF guard of the GitHub calls.
//!
//! - An app on github.com calls only `github.com` and `api.github.com`, and each address must be
//!   public.
//! - An app on a GitHub Enterprise Server calls only the host that the instance owner typed. A
//!   private address is allowed for that host, because a GitHub Enterprise Server is often on a
//!   private network. Loopback, link-local, multicast and the cloud metadata addresses stay
//!   blocked (`alerts::webhook_url::is_blocked`).
//! - Each URL must use `https` and must not hold a user name or a password.
//!
//! The guard resolves the host one time, and the request connects only to the checked addresses
//! (a [`Pin`]), so a DNS answer that changes after the check has no effect.

use std::net::IpAddr;

use reqwest::Url;
use url::Host;

use crate::alerts::webhook_url::{Pin, is_blocked};
use crate::integrations::github::DEFAULT_WEB_URL;
use crate::integrations::github::http::GithubHttp;

/// The hosts that the calls of one app can reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRules {
    hosts: Vec<String>,
    allow_private: bool,
}

impl HostRules {
    /// The rules of the app with this `web_url`.
    pub fn for_web_url(web_url: &str) -> Self {
        if web_url == DEFAULT_WEB_URL {
            return Self {
                hosts: vec!["github.com".to_owned(), "api.github.com".to_owned()],
                allow_private: false,
            };
        }

        Self {
            hosts: vec![crate::models::host_of(web_url).to_ascii_lowercase()],
            allow_private: true,
        }
    }
}

/// Why the guard refused a URL. The text is safe to show: it never holds a resolved address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Checks the URL against the rules, and resolves its host. `None` is an IP literal, which needs
/// no DNS answer.
pub async fn check(http: &GithubHttp, rules: &HostRules, url: &Url) -> Result<Option<Pin>, Refused> {
    if url.scheme() != "https" {
        return Err(Refused("The GitHub address must start with https://.".to_owned()));
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refused(
            "The GitHub address must not hold a user name or a password.".to_owned(),
        ));
    }

    let host = match url.host() {
        Some(Host::Domain(domain)) => domain.to_ascii_lowercase(),
        Some(Host::Ipv4(v4)) => v4.to_string(),
        Some(Host::Ipv6(v6)) => v6.to_string(),
        None => return Err(Refused("The GitHub address has no host.".to_owned())),
    };

    if !rules.hosts.contains(&host) && !rules.hosts.contains(&format!("[{host}]")) {
        return Err(Refused(format!(
            "The GitHub calls of this app can only go to {}.",
            rules.hosts.join(" and ")
        )));
    }

    let blocked = |address: &IpAddr| is_blocked(*address, rules.allow_private);

    if let Ok(address) = host.parse::<IpAddr>() {
        return if blocked(&address) {
            Err(blocked_message(rules.allow_private))
        } else {
            Ok(None)
        };
    }

    let mut addresses = http.resolve(&host).await;

    if addresses.is_empty() {
        return Err(Refused(format!("The host {host} has no A or AAAA record.")));
    }

    if addresses.iter().any(blocked) {
        return Err(blocked_message(rules.allow_private));
    }

    addresses.sort_by_key(IpAddr::is_ipv6);

    Ok(Some(Pin {
        host,
        port: url.port_or_known_default().unwrap_or(443),
        addresses,
    }))
}

/// The `web_url` and the `api_url` of a GitHub Enterprise Server host that the instance owner
/// typed, after the guard checked it. The input is a host name with an optional port, or an
/// `https://` URL of the host.
pub async fn enterprise_urls(http: &GithubHttp, input: &str) -> Result<(String, String), Refused> {
    let input = input.trim().trim_end_matches('/');
    let with_scheme = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = Url::parse(&with_scheme)
        .map_err(|_| Refused("Type a host name, for example github.example.com.".to_owned()))?;

    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err(Refused("Type only the host name, with no path.".to_owned()));
    }

    let origin = url.origin().ascii_serialization();
    let web_url = origin.clone();

    if web_url == DEFAULT_WEB_URL || crate::models::host_of(&web_url).eq_ignore_ascii_case("api.github.com") {
        return Err(Refused("Leave the host empty for github.com.".to_owned()));
    }

    check(http, &HostRules::for_web_url(&web_url), &url).await?;

    Ok((web_url, format!("{origin}/api/v3")))
}

fn blocked_message(allow_private: bool) -> Refused {
    if allow_private {
        Refused("The GitHub host must not point to a loopback, link-local, multicast or metadata address.".to_owned())
    } else {
        Refused("The GitHub host must point to a public address.".to_owned())
    }
}
