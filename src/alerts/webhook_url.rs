//! The SSRF guard of the channels that post to a URL.
//!
//! A Slack URL starts with `https://hooks.slack.com/`. A Discord URL starts with
//! `https://discord.com/api/webhooks/` (or the `discordapp`, `ptb` and `canary` hosts). A Google
//! Chat URL starts with `https://chat.googleapis.com/v1/spaces/`. The host of a Teams workflow has a
//! variable part, so the check compares the end of the parsed host (see [`TEAMS_HOSTS`]). A generic
//! webhook can use any `http` or `https` URL. Mothtrap makes the Telegram URL from the bot token,
//! and the URL starts with `https://api.telegram.org/bot`. A PagerDuty URL is one of two fixed URLs.
//! The send checks these URLs the same way.
//!
//! Each URL must resolve only to public addresses. The check reads the A and AAAA records, and one
//! blocked record blocks the host. Loopback, link-local, multicast, "this network" and the cloud
//! metadata addresses are always blocked. The private networks (RFC 1918, CGNAT and IPv6 ULA) are
//! blocked unless `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS` is true. An IPv6 address that holds an IPv4
//! address (mapped, compatible, NAT64, local-use NAT64 and 6to4) gets the IPv4 rules.
//!
//! The check runs on save and again on each send. The send connects only to the addresses that
//! passed the check (see [`Pin`]), so a DNS answer that changes after the check has no effect.
//!
//! The URL is parsed with the same WHATWG parser that the HTTP client uses, so the check and the
//! connection always see the same host.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::LazyLock;

use reqwest::Url;
use url::Host;

use crate::alerts::senders::ChannelType;
use crate::alerts::senders::url::mask;
use crate::alerts::webhook_http::WebhookHttp;
use crate::config::mothtrap::Mothtrap;

const SLACK_PREFIXES: &[&str] = &["https://hooks.slack.com/"];

const DISCORD_PREFIXES: &[&str] = &[
    "https://discord.com/api/webhooks/",
    "https://discordapp.com/api/webhooks/",
    "https://ptb.discord.com/api/webhooks/",
    "https://canary.discord.com/api/webhooks/",
];

const GOOGLE_CHAT_PREFIXES: &[&str] = &["https://chat.googleapis.com/v1/spaces/"];

/// The ends of the hosts of a Power Automate workflow, from the firewall list of Microsoft for the
/// trigger of a request:
/// <https://learn.microsoft.com/en-us/power-automate/ip-address-configuration>. Each one starts with
/// a dot, so `evil-logic.azure.com` and `logic.azure.com.example.com` do not match.
const TEAMS_HOSTS: &[&str] = &[
    ".api.powerplatform.com",
    ".logic.azure.com",
    // The clouds of the United States government: GCC, GCC High and DoD.
    ".api.gov.powerplatform.microsoft.us",
    ".api.high.powerplatform.microsoft.us",
    ".api.appsplatform.us",
    ".logic.azure.us",
    // The cloud of 21Vianet in China.
    ".api.powerplatform.partner.microsoftonline.cn",
    ".logic.azure.cn",
];

/// The steps to get the URL of a Teams workflow.
const TEAMS_STEPS: &str = "In Teams, open the menu (...) of the channel and click Workflows. Select \"Send webhook \
                           alerts to a channel\", save the workflow, and copy its webhook URL.";

/// Mothtrap builds the Telegram URL from the bot token. The check keeps the fixed host.
const TELEGRAM_PREFIXES: &[&str] = &["https://api.telegram.org/bot"];

/// The Events API of the two service regions of PagerDuty.
const PAGERDUTY_PREFIXES: &[&str] = &[
    "https://events.pagerduty.com/v2/enqueue",
    "https://events.eu.pagerduty.com/v2/enqueue",
];

/// Blocked also with the private opt-in.
const ALWAYS_BLOCKED: &[(&str, u8)] = &[
    ("0.0.0.0", 8),          // "this network"
    ("127.0.0.0", 8),        // loopback
    ("169.254.0.0", 16),     // link-local, with the metadata service 169.254.169.254
    ("100.100.100.200", 32), // the metadata service of Alibaba Cloud
    ("192.0.0.0", 24),       // IETF protocol assignments, with the Oracle metadata service
    ("224.0.0.0", 4),        // multicast
    ("240.0.0.0", 4),        // reserved, with the broadcast address
    ("::", 128),             // unspecified
    ("::1", 128),            // loopback
    ("fe80::", 10),          // link-local
    ("fec0::", 10),          // site-local (deprecated)
    ("ff00::", 8),           // multicast
    ("fd00:ec2::254", 128),  // the IPv6 metadata service of AWS
];

/// Blocked unless `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS` is true.
const PRIVATE: &[(&str, u8)] = &[
    ("10.0.0.0", 8),
    ("172.16.0.0", 12),
    ("192.168.0.0", 16),
    ("100.64.0.0", 10), // CGNAT
    ("fc00::", 7),      // unique local addresses
];

/// A network as an address and a prefix length.
type Network = (IpAddr, u8);

static ALWAYS_BLOCKED_NETWORKS: LazyLock<Vec<Network>> = LazyLock::new(|| networks(ALWAYS_BLOCKED));
static PRIVATE_NETWORKS: LazyLock<Vec<Network>> = LazyLock::new(|| networks(PRIVATE));

fn networks(table: &[(&str, u8)]) -> Vec<Network> {
    table
        .iter()
        .map(|(network, bits)| (network.parse().expect("the network table holds addresses"), *bits))
        .collect()
}

/// The addresses that a send may connect to: the host of the URL and the checked addresses, IPv4
/// first, so a server with no IPv6 route can connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub host: String,
    pub port: u16,
    pub addresses: Vec<IpAddr>,
}

impl Pin {
    /// The pin as `host:port:addr,...`, the `CURLOPT_RESOLVE` form of the PHP app, with each IPv6
    /// address in brackets.
    pub fn curl_resolve(&self) -> String {
        let addresses: Vec<String> = self
            .addresses
            .iter()
            .map(|address| match address {
                IpAddr::V4(v4) => v4.to_string(),
                IpAddr::V6(v6) => format!("[{v6}]"),
            })
            .collect();

        format!("{}:{}:{}", self.host, self.port, addresses.join(","))
    }

    pub fn socket_addresses(&self) -> Vec<SocketAddr> {
        self.addresses
            .iter()
            .map(|address| SocketAddr::new(*address, self.port))
            .collect()
    }
}

/// A URL that passed the check. `pin` is `None` for an IP literal, which needs no DNS answer.
/// `Debug` masks the URL, because a Slack or Discord URL holds a token.
#[derive(Clone)]
pub struct CheckedUrl {
    pub url: Url,
    pub pin: Option<Pin>,
}

impl fmt::Debug for CheckedUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CheckedUrl")
            .field("url", &mask(self.url.as_str()))
            .field("pin", &self.pin)
            .finish()
    }
}

/// Why the check refused a URL. The text is safe to show: it never holds an address that the host
/// resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(String);

impl Refused {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub fn message(&self) -> &str {
        &self.0
    }

    pub fn into_message(self) -> String {
        self.0
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Why the check refuses the URL, or `None` when the URL passes.
pub async fn error(channel_type: ChannelType, url: &str) -> laravel::Result<Option<Refused>> {
    Ok(inspect(channel_type, url).await?.err())
}

/// Checks the URL and resolves its host.
pub async fn inspect(channel_type: ChannelType, url: &str) -> laravel::Result<Result<CheckedUrl, Refused>> {
    let prefixes = match channel_type {
        ChannelType::Slack => SLACK_PREFIXES,
        ChannelType::GoogleChat => GOOGLE_CHAT_PREFIXES,
        ChannelType::Discord => DISCORD_PREFIXES,
        ChannelType::Telegram => TELEGRAM_PREFIXES,
        ChannelType::PagerDuty => PAGERDUTY_PREFIXES,
        _ => &[],
    };

    if !prefixes.is_empty() && !prefixes.iter().any(|prefix| url.starts_with(prefix)) {
        return Ok(Err(Refused::new(format!("The URL must start with {}.", prefixes[0]))));
    }

    if channel_type == ChannelType::Teams
        && let Some(refused) = teams_refusal(url)
    {
        return Ok(Err(refused));
    }

    let scheme_error = || Err(Refused::new("The URL must start with http:// or https://."));

    let Ok(parsed) = Url::parse(url) else {
        return Ok(scheme_error());
    };

    if !matches!(parsed.scheme(), "http" | "https") {
        return Ok(scheme_error());
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Ok(Err(Refused::new("The URL must not hold a user name or a password.")));
    }

    let Some(host) = parsed.host() else {
        return Ok(scheme_error());
    };

    let allow_private = allow_private();
    let blocked = |addresses: &[IpAddr]| addresses.iter().any(|address| is_blocked(*address, allow_private));

    let (host, mut addresses) = match host {
        Host::Ipv4(v4) => return Ok(literal(parsed.clone(), IpAddr::V4(v4), allow_private)),
        Host::Ipv6(v6) => return Ok(literal(parsed.clone(), IpAddr::V6(v6), allow_private)),
        Host::Domain(domain) => {
            let domain = domain.to_ascii_lowercase();
            let addresses = resolve(&domain).await?;

            (domain, addresses)
        }
    };

    if addresses.is_empty() {
        return Ok(Err(Refused::new(format!("The host {host} has no A or AAAA record."))));
    }

    if blocked(&addresses) {
        return Ok(Err(blocked_message(allow_private)));
    }

    addresses.sort_by_key(IpAddr::is_ipv6);
    let port = parsed.port_or_known_default().unwrap_or(80);

    Ok(Ok(CheckedUrl {
        url: parsed,
        pin: Some(Pin { host, port, addresses }),
    }))
}

/// Why the URL is not the URL of a Teams workflow. It reads the host that the HTTP client reads.
fn teams_refusal(url: &str) -> Option<Refused> {
    let parsed = Url::parse(url).ok().filter(|parsed| parsed.scheme() == "https");
    let host = parsed.as_ref().and_then(Url::host_str).unwrap_or_default();

    if TEAMS_HOSTS
        .iter()
        .any(|end| host.strip_suffix(end).is_some_and(|start| !start.is_empty()))
    {
        return None;
    }

    // The URLs of the Office 365 connectors.
    if host.ends_with(".webhook.office.com") || matches!(host, "outlook.office.com" | "outlook.office365.com") {
        return Some(Refused::new(format!(
            "Microsoft retired this type of webhook in May 2026, so Teams does not show its messages. Make a \
             workflow. {TEAMS_STEPS}"
        )));
    }

    Some(Refused::new(format!(
        "The URL must be the https:// webhook URL of a Teams workflow. {TEAMS_STEPS}"
    )))
}

fn literal(url: Url, address: IpAddr, allow_private: bool) -> Result<CheckedUrl, Refused> {
    if is_blocked(address, allow_private) {
        return Err(blocked_message(allow_private));
    }

    Ok(CheckedUrl { url, pin: None })
}

/// Whether the opt-in `MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS` is on.
pub fn allow_private() -> bool {
    laravel::config().section::<Mothtrap>().allow_private_webhooks
}

fn blocked_message(allow_private: bool) -> Refused {
    if allow_private {
        Refused::new("The URL must not point to a loopback, link-local, multicast or metadata address.")
    } else {
        Refused::new(
            "The URL must not point to a private, loopback, link-local, multicast or metadata address. To send to a \
             private network, set MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS=true.",
        )
    }
}

/// The A and AAAA addresses of the host, with no duplicates, from the [`WebhookHttp`] service.
async fn resolve(host: &str) -> laravel::Result<Vec<IpAddr>> {
    let http = laravel::resolve::<WebhookHttp>().await?;
    let mut addresses = Vec::new();

    for address in http.resolve(host).await {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }

    Ok(addresses)
}

/// Whether a text address is blocked. A text that is not an address is blocked.
pub fn is_blocked_text(address: &str, allow_private: bool) -> bool {
    address
        .parse::<IpAddr>()
        .map_or(true, |address| is_blocked(address, allow_private))
}

/// Whether a send must not connect to the address.
pub fn is_blocked(address: IpAddr, allow_private: bool) -> bool {
    if let IpAddr::V6(v6) = address
        && let Some(v4) = embedded_ipv4(v6)
    {
        return is_blocked(IpAddr::V4(v4), allow_private);
    }

    if ALWAYS_BLOCKED_NETWORKS
        .iter()
        .any(|(network, bits)| in_range(address, *network, *bits))
    {
        return true;
    }

    !allow_private
        && PRIVATE_NETWORKS
            .iter()
            .any(|(network, bits)| in_range(address, *network, *bits))
}

/// The IPv4 address inside an IPv4-mapped (`::ffff:0:0/96`), IPv4-compatible (`::/96`), NAT64
/// (`64:ff9b::/96`), local-use NAT64 (`64:ff9b:1::/48`, RFC 8215) or 6to4 (`2002::/16`) address.
/// `::` and `::1` are in `::/96`, but they are not IPv4 addresses.
///
/// A local-use NAT64 address gives its last 32 bits, as with a `/96` translator. A translator with
/// a shorter prefix puts the IPv4 bits higher, and the last 32 bits are then zero. `0.0.0.0/8` is
/// blocked, so such an address is blocked too.
fn embedded_ipv4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if v6 == Ipv6Addr::UNSPECIFIED || v6 == Ipv6Addr::LOCALHOST {
        return None;
    }

    let o = v6.octets();
    let address = IpAddr::V6(v6);

    if in_range(address, MAPPED, 96)
        || in_range(address, COMPATIBLE, 96)
        || in_range(address, NAT64, 96)
        || in_range(address, LOCAL_NAT64, 48)
    {
        return Some(Ipv4Addr::new(o[12], o[13], o[14], o[15]));
    }

    in_range(address, SIX_TO_FOUR, 16).then(|| Ipv4Addr::new(o[2], o[3], o[4], o[5]))
}

/// `::ffff:0:0`, the IPv4-mapped prefix.
const MAPPED: IpAddr = IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0, 0));

/// `::`, the IPv4-compatible prefix.
const COMPATIBLE: IpAddr = IpAddr::V6(Ipv6Addr::UNSPECIFIED);

/// `64:ff9b::`, the well-known NAT64 prefix (RFC 6052).
const NAT64: IpAddr = IpAddr::V6(Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0));

/// `64:ff9b:1::`, the local-use NAT64 prefix (RFC 8215).
const LOCAL_NAT64: IpAddr = IpAddr::V6(Ipv6Addr::new(0x64, 0xff9b, 1, 0, 0, 0, 0, 0));

/// `2002::`, the 6to4 prefix.
const SIX_TO_FOUR: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0));

fn in_range(address: IpAddr, network: IpAddr, bits: u8) -> bool {
    match (address, network) {
        (IpAddr::V4(address), IpAddr::V4(network)) => prefix_matches(&address.octets(), &network.octets(), bits),
        (IpAddr::V6(address), IpAddr::V6(network)) => prefix_matches(&address.octets(), &network.octets(), bits),
        _ => false,
    }
}

fn prefix_matches(address: &[u8], network: &[u8], bits: u8) -> bool {
    let bytes = usize::from(bits / 8);

    if address[..bytes] != network[..bytes] {
        return false;
    }

    let rest = bits % 8;

    if rest == 0 {
        return true;
    }

    let mask = 0xFF_u8 << (8 - rest);

    address[bytes] & mask == network[bytes] & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ranges_match_by_prefix() {
        assert!(is_blocked_text("172.31.255.255", false));
        assert!(!is_blocked_text("172.32.0.0", false));
        assert!(is_blocked_text("100.127.255.255", false));
        assert!(!is_blocked_text("100.128.0.0", false));
        assert!(!is_blocked_text("93.184.215.14", false));
        assert!(!is_blocked_text("2606:2800:220:1::1", false));
    }

    #[test]
    fn the_local_use_nat64_prefix_gets_the_ipv4_rules() {
        // RFC 8215: 64:ff9b:1::/48 with a /96 translator, so the last 32 bits are the address.
        assert!(is_blocked_text("64:ff9b:1::a9fe:a9fe", true));
        assert!(is_blocked_text("64:ff9b:1:ffff::a00:5", false));
        assert!(!is_blocked_text("64:ff9b:1:ffff::a00:5", true));
        assert!(!is_blocked_text("64:ff9b:1::5db8:d70e", false));
        // The end of the /48 is not NAT64.
        assert!(!is_blocked_text("64:ff9b:2::a9fe:a9fe", false));
    }

    #[test]
    fn a_text_that_is_not_an_address_is_blocked() {
        assert!(is_blocked_text("not-an-address", false));
        assert!(is_blocked_text("999.1.1.1", true));
        assert!(is_blocked_text("", true));
    }

    #[test]
    fn the_curl_form_puts_ipv6_in_brackets() {
        let pin = Pin {
            host: "dual.example.com".to_owned(),
            port: 8443,
            addresses: vec!["93.184.215.14".parse().unwrap(), "2606:2800:220:1::1".parse().unwrap()],
        };

        assert_eq!(
            pin.curl_resolve(),
            "dual.example.com:8443:93.184.215.14,[2606:2800:220:1::1]"
        );
    }
}
