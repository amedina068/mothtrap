//! The allowed origins of a browser key (`project_keys.allowed_origins`, `docs/ingest-v1.md`,
//! section 4, "Allowed origins").
//!
//! An entry is an origin: `scheme://host` or `scheme://host:port`. The scheme is `https`, or
//! `http` for the hosts `localhost` and `127.0.0.1` only. An entry is kept in lowercase, with no
//! default port and no trailing slash. An entry can start the host with `*.` for the subdomains of
//! a domain: the `*` matches exactly one DNS label, and at least two labels follow it. A list has
//! at most 20 entries. Null or an empty list allows each origin.
//!
//! The Keys page and the actions use `normalize_list` to check and store a list. The ingest loads
//! each stored list into an `OriginList` with its key, so the check of a request compares the
//! `Origin` header with the parsed entries and parses no JSON.

/// The most entries in one list.
pub const MAX_ORIGINS: usize = 20;

/// The longest entry, in characters.
const MAX_ENTRY_CHARS: usize = 255;

/// The hosts that can use the scheme `http`.
const HTTP_HOSTS: [&str; 2] = ["localhost", "127.0.0.1"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Https,
    Http,
}

impl Scheme {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "https" => Some(Self::Https),
            "http" => Some(Self::Http),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Https => "https",
            Self::Http => "http",
        }
    }

    fn default_port(self) -> u16 {
        match self {
            Self::Https => 443,
            Self::Http => 80,
        }
    }
}

/// The host part of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Host {
    /// One host, for example `shop.example.com`.
    Exact(String),
    /// `*.example.com`: one more label in front of the domain. The value is the domain.
    Subdomains(String),
}

/// One parsed entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pattern {
    scheme: Scheme,
    host: Host,
    /// `None` for the default port of the scheme.
    port: Option<u16>,
}

impl Pattern {
    fn matches(&self, origin: &Origin<'_>) -> bool {
        if self.scheme != origin.scheme || self.port != origin.port {
            return false;
        }
        match &self.host {
            Host::Exact(host) => *host == origin.host,
            Host::Subdomains(domain) => origin
                .host
                .strip_suffix(domain.as_str())
                .and_then(|rest| rest.strip_suffix('.'))
                .is_some_and(|label| !label.is_empty() && !label.contains('.')),
        }
    }

    /// The stored text of the entry.
    fn text(&self) -> String {
        let host = match &self.host {
            Host::Exact(host) => host.clone(),
            Host::Subdomains(domain) => format!("*.{domain}"),
        };
        match self.port {
            Some(port) => format!("{}://{host}:{port}", self.scheme.name()),
            None => format!("{}://{host}", self.scheme.name()),
        }
    }
}

/// The `Origin` header of a request, in lowercase and with no default port.
struct Origin<'a> {
    scheme: Scheme,
    host: &'a str,
    port: Option<u16>,
}

/// Splits `scheme://host[:port]` into its parts. `None` when the text has another form: a path,
/// a query, a user name, a bracket host, an empty host or a port that is not 1 to 65535. The text
/// must be lowercase.
fn split(text: &str) -> Option<(Scheme, &str, Option<u16>)> {
    let (scheme, rest) = text.split_once("://")?;
    let scheme = Scheme::parse(scheme)?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', '[', ']', '\\']) {
        return None;
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let port: u16 = port.parse().ok().filter(|port| *port > 0)?;
            (host, Some(port).filter(|port| *port != scheme.default_port()))
        }
        None => (rest, None),
    };
    (!host.is_empty()).then_some((scheme, host, port))
}

/// True for a DNS label: 1 to 63 of `a-z`, `0-9` and `-`, with no `-` at the start or the end.
fn label_ok(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// True for a host name, or for an IPv4 address in dotted form.
fn host_ok(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    // A last label of digits only is an IP address with a bad form, not a host name.
    labels.iter().all(|label| label_ok(label))
        && labels
            .last()
            .is_some_and(|last| !last.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Parses one entry. The error is the reason for a person.
fn parse_entry(entry: &str) -> Result<Pattern, &'static str> {
    if entry.chars().count() > MAX_ENTRY_CHARS {
        return Err("it is longer than 255 characters");
    }
    if !entry.is_ascii() {
        return Err("it has a character that is not ASCII. Write an international domain in its xn-- form");
    }
    let text = entry.to_ascii_lowercase();
    let text = text.strip_suffix('/').unwrap_or(&text);
    let Some((scheme, host, port)) = split(text) else {
        return Err("it is not an origin. Write scheme://host or scheme://host:port, with no path");
    };
    let host = match host.strip_prefix("*.") {
        Some(domain) => {
            if scheme != Scheme::Https {
                return Err("a wildcard entry must use https");
            }
            if domain.split('.').count() < 2 || domain.parse::<std::net::Ipv4Addr>().is_ok() || !host_ok(domain) {
                return Err(
                    "a wildcard entry needs a domain with at least two labels after *., for example *.example.com",
                );
            }
            Host::Subdomains(domain.to_owned())
        }
        None => {
            if !host_ok(host) {
                return Err("the host is not a valid host name");
            }
            if scheme == Scheme::Http && !HTTP_HOSTS.contains(&host) {
                return Err("use https. Only localhost and 127.0.0.1 can use http");
            }
            Host::Exact(host.to_owned())
        }
    };
    Ok(Pattern { scheme, host, port })
}

/// Checks and normalizes a list of entries: lowercase, no default port, no trailing slash. It
/// drops empty entries and repeated entries and keeps the order. The error names the first bad
/// entry.
pub fn normalize_list(entries: &[String]) -> Result<Vec<String>, String> {
    let mut list: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let pattern = parse_entry(entry).map_err(|reason| format!("The origin {entry} is not valid: {reason}."))?;
        let text = pattern.text();
        if !list.contains(&text) {
            list.push(text);
        }
    }
    if list.len() > MAX_ORIGINS {
        return Err(format!(
            "A browser key can have at most {MAX_ORIGINS} allowed origins. Use a wildcard entry, for example https://*.example.com."
        ));
    }
    Ok(list)
}

/// The parsed list of a browser key. The ingest keeps it in the key cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginList(Vec<Pattern>);

impl OriginList {
    /// The list of the stored JSON text. `None` for null or an empty list: then the key allows
    /// each origin. A stored text that is not a list of valid entries gives a list that allows no
    /// origin, so a bad value never opens the key to each origin.
    pub fn from_json(text: Option<&str>) -> Option<Self> {
        let text = text?;
        let Ok(entries) = serde_json::from_str::<Option<Vec<String>>>(text) else {
            tracing::warn!("A browser key has allowed origins that are not a JSON list. The key allows no origin.");
            return Some(Self(Vec::new()));
        };
        let entries = entries.unwrap_or_default();
        if entries.is_empty() {
            return None;
        }
        match entries.iter().map(|entry| parse_entry(entry)).collect() {
            Ok(patterns) => Some(Self(patterns)),
            Err(_) => {
                tracing::warn!("A browser key has an allowed origin that is not valid. The key allows no origin.");
                Some(Self(Vec::new()))
            }
        }
    }

    /// True when the `Origin` header value matches an entry. The value `null` and a value that is
    /// not an origin match no entry.
    pub fn allows(&self, origin: &str) -> bool {
        if origin.len() > MAX_ENTRY_CHARS || !origin.is_ascii() {
            return false;
        }
        let origin = origin.trim().to_ascii_lowercase();
        let Some((scheme, host, port)) = split(&origin) else {
            return false;
        };
        let origin = Origin { scheme, host, port };
        self.0.iter().any(|pattern| pattern.matches(&origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> Result<Vec<String>, String> {
        normalize_list(&entries.iter().map(|entry| (*entry).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn a_list_is_normalized() {
        assert_eq!(
            list(&[
                " HTTPS://Shop.Example.com/ ",
                "https://shop.example.com:443",
                "https://*.Example.org",
                "http://localhost:5173",
                "http://127.0.0.1:80",
                "https://10.0.0.5:8443",
                "",
            ]),
            Ok(vec![
                "https://shop.example.com".to_owned(),
                "https://*.example.org".to_owned(),
                "http://localhost:5173".to_owned(),
                "http://127.0.0.1".to_owned(),
                "https://10.0.0.5:8443".to_owned(),
            ])
        );
        assert_eq!(list(&[]), Ok(Vec::new()));
    }

    #[test]
    fn bad_entries_are_refused() {
        for entry in [
            "example.com",
            "ftp://example.com",
            "http://example.com",
            "https://example.com/path",
            "https://example.com//",
            "https://example.com?a=1",
            "https://example.com#top",
            "https://user@example.com",
            "https://example.com:",
            "https://example.com:0",
            "https://example.com:99999",
            "https://exa mple.com",
            "https://-example.com",
            "https://example..com",
            "https://bücher.example",
            "https://[::1]",
            "https://1.2.3.999",
            "*",
            "https://*",
            "https://*.",
            "https://*.com",
            "https://*.10.0.0.5",
            "https://*.*.example.com",
            "https://shop.*.example.com",
            "http://*.localhost",
            "null",
        ] {
            assert!(list(&[entry]).is_err(), "{entry}");
        }
        let many: Vec<String> = (0..21).map(|n| format!("https://app{n}.example.com")).collect();
        assert!(normalize_list(&many).is_err());
        let twenty: Vec<String> = (0..20).map(|n| format!("https://app{n}.example.com")).collect();
        assert_eq!(normalize_list(&twenty).map(|list| list.len()), Ok(20));
    }

    #[test]
    fn the_match_rules() {
        let origins = OriginList::from_json(Some(
            r#"["https://shop.example.com", "https://*.example.org", "http://localhost:5173"]"#,
        ))
        .unwrap();
        for allowed in [
            "https://shop.example.com",
            "HTTPS://SHOP.EXAMPLE.COM",
            "https://shop.example.com:443",
            "https://eu.example.org",
            "http://localhost:5173",
        ] {
            assert!(origins.allows(allowed), "{allowed}");
        }
        for refused in [
            "https://example.com",
            "https://shop.example.com:8443",
            "http://shop.example.com",
            "https://shop.example.com.evil.test",
            "https://example.org",
            "https://a.b.example.org",
            "https://evilexample.org",
            "https://.example.org",
            "http://eu.example.org",
            "http://localhost",
            "https://localhost:5173",
            "null",
            "",
            "https://shop.example.com/",
        ] {
            assert!(!origins.allows(refused), "{refused}");
        }
    }

    #[test]
    fn an_empty_or_bad_stored_list() {
        assert_eq!(OriginList::from_json(None), None);
        assert_eq!(OriginList::from_json(Some("null")), None);
        assert_eq!(OriginList::from_json(Some("[]")), None);
        // A bad stored value allows no origin.
        for bad in ["not json", r#"{"a": 1}"#, r#"["example.com"]"#] {
            let origins = OriginList::from_json(Some(bad)).unwrap();
            assert!(!origins.allows("https://example.com"), "{bad}");
        }
    }
}
