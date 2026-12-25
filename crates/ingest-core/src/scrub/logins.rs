//! The login of a URL or of a host, for the place where an email address
//! stays: `https://ana@example.com:hunter2@host` and `ana:hunter2@host.com`.
//! Without these rules, the password looks like the name of an address.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::text::{Edits, compile, replace};
use crate::model::FILTERED;

/// A URL with an address as its user, also with `%40` in place of `@`.
static ADDRESS_LOGIN: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)\b([a-z][a-z0-9+.\-]*:\\*/\\*/)[^\s/\\:@?#]+(?:@|%40)[^\s/\\:@?#]+:[^\s/@]+@"));

/// A URL with a login and no password. The login can be a token.
static LONE_LOGIN: LazyLock<Regex> =
    LazyLock::new(|| compile(r#"(?i)\b([a-z][a-z0-9+.\-]*:\\*/\\*/)[^\s/\\:@?#"'<>`,;()\[\]]+@"#));

/// A URL with a `/` in its password. The part before the `/` is not a port.
static SLASH_PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    compile(r#"(?i)\b([a-z][a-z0-9+.\-]*:\\*/\\*/[^\s/:@]*:)[^\s/@:]*[^\s/@:0-9\[\]][^\s/@:]*/[^\s@"'<>?]*@"#)
});

/// `user:password@host.com` with no scheme.
static HOST_LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    compile(r#"([A-Za-z0-9._%+\-]*):([^\s:/@"'<>`,;=&?#(){}\[\]]+)@(?:[A-Za-z0-9\-]+\.)+[A-Za-z]{2,}"#)
});

/// The words before a colon and an address: `to:ana@example.com`.
const LABELS: [&str; 17] = [
    "mailto",
    "email",
    "emails",
    "mail",
    "correo",
    "to",
    "from",
    "cc",
    "bcc",
    "customer",
    "contact",
    "recipient",
    "sender",
    "sip",
    "sips",
    "acct",
    "xmpp",
];

/// Filters each login that is not only `user:password` in a URL. The host stays.
pub(super) fn logins(text: &str) -> Cow<'_, str> {
    let mut result = Cow::Borrowed(text);
    if text.contains(':') {
        if text.contains('/') {
            let login = format!("${{1}}{FILTERED}@");
            result = replace(result, |text| ADDRESS_LOGIN.replace_all(text, login.as_str()));
            result = replace(result, |text| LONE_LOGIN.replace_all(text, login.as_str()));
            result = replace(result, |text| SLASH_PASSWORD.replace_all(text, login.as_str()));
        }
        result = replace(result, host_logins);
    }
    result
}

/// Filters the password of `user:password@host.com`. An address after a label
/// stays, but not before a port or a path: `email:ana@example.com`.
fn host_logins(text: &str) -> Cow<'_, str> {
    let mut edits = Edits::new(text);
    for found in HOST_LOGIN.captures_iter(text) {
        let (Some(whole), Some(user), Some(password)) = (found.get(0), found.get(1), found.get(2)) else {
            continue;
        };
        let after = text.get(whole.end()..).unwrap_or_default().as_bytes();
        let is_server = match after {
            [b'/', ..] => true,
            [b':', port, ..] => port.is_ascii_digit(),
            _ => false,
        };
        let label = user
            .as_str()
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or_default();
        let is_address = user.is_empty() || LABELS.iter().any(|word| label.eq_ignore_ascii_case(word));
        if is_server || !is_address {
            edits.replace(password.start(), password.end(), FILTERED);
        }
    }
    edits.finish()
}

#[cfg(test)]
mod tests {
    use super::logins;

    #[test]
    fn a_login_is_filtered_and_an_address_stays() {
        for (text, expected) in [
            ("https://ana@a.test:hunter2@b.test/x", "https://[Filtered]@b.test/x"),
            ("https://ana%40a.test:[Filtered]@b.test", "https://[Filtered]@b.test"),
            (r"https:\/\/f00ba4@b.test\/x", r"https:\/\/[Filtered]@b.test\/x"),
            ("https://app:hun/ter2@b.test/x", "https://app:[Filtered]@b.test/x"),
            ("redis app:hunter2@b.test:6379", "redis app:[Filtered]@b.test:6379"),
            ("redis :hunter2@b.test:6379", "redis :[Filtered]@b.test:6379"),
            ("user:hunter2@b.test", "user:[Filtered]@b.test"),
            (
                "customer_email:ana@b.test, to:ana@b.test",
                "customer_email:ana@b.test, to:ana@b.test",
            ),
            ("https://b.test:8080/@ana/x@1.2", "https://b.test:8080/@ana/x@1.2"),
            ("at 10:30 ana@b.test", "at 10:30 ana@b.test"),
            (r#"{"a":"ana@b.test"}"#, r#"{"a":"ana@b.test"}"#),
        ] {
            assert_eq!(logins(text), expected, "{text}");
        }
    }
}
