//! The checks that each URL parser of "Link a ticket" shares. A tracker with a fixed web host uses
//! them: Linear, Shortcut and Jira.

use reqwest::Url;

/// The path segments of an `https` URL on the host, or `None`. The URL has no user name, no
/// password and no port. The query and the fragment do not count, and neither does a `/` at the end.
pub fn segments(text: &str, host: &str) -> Option<Vec<String>> {
    let url = Url::parse(text.trim()).ok()?;

    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !url.host_str()?.eq_ignore_ascii_case(host)
    {
        return None;
    }

    let mut segments: Vec<String> = url.path_segments()?.map(str::to_owned).collect();

    if segments.last().is_some_and(String::is_empty) {
        segments.pop();
    }

    Some(segments)
}

/// The URL name of a workspace in lowercase, or `None`.
pub fn workspace(text: &str) -> Option<String> {
    let ok = (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));

    ok.then(|| text.to_ascii_lowercase())
}

/// The number of a ticket, or `None`. It has 1 to 12 digits and is not zero.
pub fn number(text: &str) -> Option<u64> {
    if text.len() > 12 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    text.parse().ok().filter(|number| *number > 0)
}
