//! The login of a URL or of a host: `https://ana@example.com:hunter2@host` and
//! `ana:hunter2@host.com`, also in percent-encoded text. An email address stays, so
//! these rules must tell a password from the name of an address.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::text::{Edits, compile};
use crate::model::FILTERED;

/// The text between the scheme and the login of a URL. JSON text can have `\/`.
static URL_START: LazyLock<Regex> = LazyLock::new(|| compile(r":\\*/\\*/"));

/// `URL_START` in percent-encoded text, also when the text is encoded two times.
static ENCODED_URL_START: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)(?::|%(?:25)*3a)(?:%(?:25)*2f){2}"));

/// `user:password@host.com` with no scheme. The password goes to the last `@` before a host.
static HOST_LOGIN: LazyLock<Regex> =
    LazyLock::new(|| compile(r#"([A-Za-z0-9._%+\-]*):([^\s:/"'<>`){}\[\]]+)@(?:[A-Za-z0-9\-]+\.)+[A-Za-z]{2,}"#));

/// `HOST_LOGIN` in percent-encoded text. The password has the characters of
/// `HOST_LOGIN`, so it has no `%2F` and no `%22`.
static ENCODED_HOST_LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        r"(?i)([a-z0-9._+\-]*)%(?:25)*3a",
        r"((?:[a-z0-9._~+!*$\-]|%(?:25)*",
        r"(?:[489a-f][0-9a-f]|2[134-689a-e]|3[0-9bdf]|5[0-9aef]|6[1-9a-f]|7[0-9ace]))+)",
        r"%(?:25)*40(?:[a-z0-9\-]+\.)+[a-z]{2,}",
    ))
});

/// The full host of an address.
static HOST: LazyLock<Regex> = LazyLock::new(|| compile(r"^(?:[A-Za-z0-9\-]+\.)+[A-Za-z]{2,}$"));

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

/// The marks between two parts of a text such as `10:30,ana@example.com`. A password can also have
/// them.
const MARKS: [char; 7] = [',', ';', '&', '?', '#', '(', '|'];

/// More words before an `=` and an address: `log:user=ana@example.com`.
const NAMES: [&str; 5] = ["user", "username", "login", "owner", "author"];

/// The longest port.
const MAX_PORT_DIGITS: usize = 5;

/// The longest part of a time after its last `:`, for example `55.123456+00`.
const MAX_SECONDS: usize = 16;

/// Filters the login of each URL in a text with `@`. The host stays.
pub(super) fn of_urls(text: &str) -> Cow<'_, str> {
    url_logins(text, false)
}

/// Filters the password of each `user:password@host.com` in a text with `@`. The rules for a key with
/// a value come first, because they can filter more: `password: a:b@host.com`.
pub(super) fn of_hosts(text: &str) -> Cow<'_, str> {
    host_logins(text, false)
}

/// `of_urls` for a text with `%40` or `%2540` in place of `@`.
pub(super) fn of_encoded_urls(text: &str) -> Cow<'_, str> {
    url_logins(text, true)
}

/// `of_hosts` for a text with `%40` or `%2540` in place of `@`.
pub(super) fn of_encoded_hosts(text: &str) -> Cow<'_, str> {
    host_logins(text, true)
}

/// The character at the index and the index after it. In encoded text, `%40` and `%2540` are `@`.
fn character(bytes: &[u8], index: usize, encoded: bool) -> Option<(u8, usize)> {
    let byte = *bytes.get(index)?;
    if !encoded || byte != b'%' {
        return Some((byte, index + 1));
    }
    let hex = |at: usize| {
        let digit = |at: usize| bytes.get(at).and_then(|&byte| char::from(byte).to_digit(16));
        u8::try_from(digit(at)? * 16 + digit(at + 1)?).ok()
    };
    let mut at = index + 1;
    while bytes.get(at..at + 2) == Some(b"25") && hex(at + 2).is_some() {
        at += 2;
    }
    Some(hex(at).map_or((byte, index + 1), |byte| (byte, at + 2)))
}

/// Decodes a percent-encoded text. A character that is not ASCII becomes `?`.
fn decoded(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut index = 0;
    while let Some((byte, next)) = character(text.as_bytes(), index, true) {
        decoded.push(if byte.is_ascii() { char::from(byte) } else { '?' });
        index = next;
    }
    decoded
}

/// The login of one URL.
#[derive(Default)]
struct Login {
    /// The start and the end of the first `:`.
    colon: Option<(usize, usize)>,
    /// The start of the last `@`.
    at: Option<usize>,
    /// The user has an `@`.
    has_address: bool,
    /// The index where the search for the next URL starts.
    end: usize,
}

/// The text after the last `@` or after a `:`.
#[derive(Clone, Copy)]
struct Piece {
    start: usize,
    after_colon: bool,
    has_dot: bool,
    /// It is a port, or a part of an address of IP version 6.
    is_port: bool,
}

impl Piece {
    fn at(start: usize, after_colon: bool) -> Self {
        Self {
            start,
            after_colon,
            has_dot: false,
            is_port: true,
        }
    }

    fn read(&mut self, byte: u8) {
        self.has_dot |= byte == b'.';
        self.is_port &= byte.is_ascii_digit() || matches!(byte, b'[' | b']' | b':' | b'\\');
    }

    /// True when the text to the index is a host or a port, and not a part of a password.
    fn is_host(self, bytes: &[u8], index: usize) -> bool {
        let text = bytes.get(self.start..index).unwrap_or_default();
        if self.after_colon {
            self.is_port
        } else {
            self.has_dot || text.eq_ignore_ascii_case(b"localhost")
        }
    }
}

impl Login {
    /// Reads the login that starts at the index. It goes to the last `@` before a `/`, a `?`, a `#`,
    /// a quote or white space.
    ///
    /// A password can also have these marks, but no white space. So the login goes on after a mark
    /// when the text before the mark is not a host or a port, and more text with an `@` follows.
    fn read(bytes: &[u8], start: usize, encoded: bool) -> Self {
        let mut login = Self::default();
        let mut piece = Piece::at(start, false);
        let mut index = start;
        while let Some((byte, next)) = character(bytes, index, encoded) {
            match byte {
                b'<' | b'>' => break,
                _ if byte.is_ascii_whitespace() => break,
                // In encoded text, this mark ends the parameter that has the URL.
                b'&' | b'"' | b'\'' if encoded && next == index + 1 => break,
                b'@' => {
                    login.at = Some(index);
                    piece = Piece::at(next, false);
                }
                b':' => {
                    if starts_url(bytes, next, encoded) {
                        break;
                    }
                    let is_first = login.colon.is_none();
                    if is_first {
                        login.colon = Some((index, next));
                        login.has_address = login.at.is_some();
                    }
                    if is_first || login.at.is_some() {
                        piece = Piece::at(next, true);
                    } else {
                        piece.read(byte);
                    }
                }
                b'/' | b'?' | b'#' | b'"' | b'\'' | b'`' => {
                    let has_login = login.at.is_some() || login.colon.is_some();
                    if !has_login || piece.is_host(bytes, index) {
                        break;
                    }
                }
                _ => piece.read(byte),
            }
            index = next;
        }
        login.end = index;
        login
    }
}

/// True for the two `/` of a URL. They come after its first `:`.
fn starts_url(bytes: &[u8], start: usize, encoded: bool) -> bool {
    let mut index = start;
    for _ in 0..2 {
        while bytes.get(index) == Some(&b'\\') {
            index += 1;
        }
        match character(bytes, index, encoded) {
            Some((b'/', next)) => index = next,
            _ => return false,
        }
    }
    true
}

/// Filters the password of each URL. If the user is an address, or if the login has no password,
/// the full login is filtered: it can be a token.
fn url_logins(text: &str, encoded: bool) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let url_start: &Regex = if encoded { &ENCODED_URL_START } else { &URL_START };
    let mut edits = Edits::new(text);
    let mut index = 0;
    while let Some(found) = url_start.find_at(text, index) {
        let start = found.end();
        index = start;
        let has_scheme = found.start().checked_sub(1).and_then(|before| bytes.get(before));
        if !has_scheme.is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        let login = Login::read(bytes, start, encoded);
        index = login.end;
        let Some(at) = login.at else {
            continue;
        };
        let part = |start: usize| text.get(start..at).unwrap_or_default();
        let from = match login.colon.filter(|(colon, _)| *colon < at) {
            Some((colon, password)) => {
                let user = text.get(start..colon).unwrap_or_default();
                let is_address = login.has_address || user.contains("%40");
                if is_address { start } else { password }
            }
            // A list of hosts is not a login.
            None if part(start).contains([',', ';', '(', ')', '[', ']']) => continue,
            None => start,
        };
        if from < at && part(from) != FILTERED {
            edits.replace(from, at, FILTERED);
        }
    }
    edits.finish()
}

/// Filters the password of `user:password@host.com`. An address after a label stays, but not before
/// a port or a path: `email:ana@example.com`.
fn host_logins(text: &str, encoded: bool) -> Cow<'_, str> {
    let host_login: &Regex = if encoded { &ENCODED_HOST_LOGIN } else { &HOST_LOGIN };
    let mut edits = Edits::new(text);
    for found in host_login.captures_iter(text) {
        let (Some(whole), Some(user), Some(password)) = (found.get(0), found.get(1), found.get(2)) else {
            continue;
        };
        let mut end = password.end();
        let clear = if encoded {
            Cow::Owned(decoded(password.as_str()))
        } else {
            Cow::Borrowed(password.as_str())
        };
        let mut clear: &str = &clear;
        let (mark, next) = character(text.as_bytes(), whole.end(), encoded).unwrap_or_default();
        let after = character(text.as_bytes(), next, encoded).map_or(0, |(byte, _)| byte);
        let mut is_server = mark == b'/' || (mark == b':' && after.is_ascii_digit());
        if !encoded && is_list(clear) {
            // Only the first address of a list can be a login.
            is_server = false;
            clear = clear.split('@').next().unwrap_or_default();
            end = password.start() + clear.len();
        }
        let before = whole.start().checked_sub(1).and_then(|at| text.as_bytes().get(at));
        if user.is_empty() && before == Some(&b':') && clear.split(MARKS).all(is_mailbox) {
            // `Mailer::send(ana@example.com)`
            continue;
        }
        if is_password(user.as_str(), clear, is_server) {
            edits.replace(password.start(), end, FILTERED);
        }
    }
    edits.finish()
}

/// True for `ana@example.com,eva`: a list of addresses with no last host.
fn is_list(text: &str) -> bool {
    let Some((addresses, last)) = text.rsplit_once([',', ';']) else {
        return false;
    };
    let is_address =
        |text: &str| matches!(text.split_once('@'), Some((name, host)) if is_mailbox(name) && HOST.is_match(host));
    is_mailbox(last) && addresses.split([',', ';']).all(is_address)
}

/// True when the text between a colon and the `@` of a host is not the name of an address.
fn is_password(user: &str, text: &str, is_server: bool) -> bool {
    if is_server {
        return true;
    }
    if (user.is_empty() || is_label(user, &LABELS)) && text.split([',', ';']).all(is_mailbox) {
        return false;
    }
    let Some((before, last)) = text.rsplit_once(MARKS) else {
        // `log:email=ana@example.com`
        return !text
            .split_once('=')
            .is_some_and(|(name, value)| (is_label(name, &LABELS) || is_label(name, &NAMES)) && is_mailbox(value));
    };
    if let Some((name, value)) = last.split_once('=') {
        // `status:active,owner=ana@example.com`
        let is_name = name.len() > 1 && name.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'_');
        return !(is_name && is_mailbox(value));
    }
    // `10:30:55.123Z,ana@example.com` and `db.test:5432,ana@example.com`
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_time = is_digits(user)
        && before.starts_with(|c: char| c.is_ascii_digit())
        && before.len() <= MAX_SECONDS
        && before
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b".+-Z".contains(&byte));
    let is_port = user.contains('.') && is_digits(before) && before.len() <= MAX_PORT_DIGITS;
    !((is_time || is_port) && is_mailbox(last))
}

/// True when the last word of the text is one of the words: `email` in `customer_email`.
fn is_label(text: &str, words: &[&str]) -> bool {
    let last = text
        .rsplit(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or_default();
    words.iter().any(|word| last.eq_ignore_ascii_case(word))
}

/// True for a text that looks like the name of a mailbox. A text with upper case, lower case and
/// digits looks like a password.
fn is_mailbox(text: &str) -> bool {
    let has = |matches: fn(&u8) -> bool| text.as_bytes().iter().any(matches);
    let is_mixed = has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit);
    !text.is_empty()
        && !is_mixed
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._%+-".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::super::text::replace;
    use super::{of_encoded_hosts, of_encoded_urls, of_hosts, of_urls};

    fn logins(text: &str) -> String {
        replace(of_urls(text), of_hosts).into_owned()
    }

    fn encoded_logins(text: &str) -> String {
        replace(of_encoded_urls(text), of_encoded_hosts).into_owned()
    }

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

    #[test]
    fn the_password_of_a_url_goes_to_the_last_mark() {
        for (text, expected) in [
            ("pg://app:P@ss@db:5432/app", "pg://app:[Filtered]@db:5432/app"),
            ("redis://:p@X@host", "redis://:[Filtered]@host"),
            ("smtp://ana@ex.com:p@X@b.test:587", "smtp://[Filtered]@b.test:587"),
            (r"pg:\/\/app:P@ss@db\/app", r"pg:\/\/app:[Filtered]@db\/app"),
            ("pg://app:P@s/s#w?d@db.test/app", "pg://app:[Filtered]@db.test/app"),
            ("pg://app:P@ss@db/app/x@y", "pg://app:[Filtered]@y"),
            ("http://a:b@localhost/@ana", "http://a:[Filtered]@localhost/@ana"),
            (
                "http://a:b@b.test/@ana/x@2x.png",
                "http://a:[Filtered]@b.test/@ana/x@2x.png",
            ),
            (
                "http://a:b@b.test?u=ana@b.test",
                "http://a:[Filtered]@b.test?u=ana@b.test",
            ),
            ("http://[::1]:80/a@b", "http://[::1]:80/a@b"),
            (r#"pg://a@b.test:x"y{z@c.test:55/d"#, "pg://[Filtered]@c.test:55/d"),
            (
                r#""http://a@b.test:80","c@d.test""#,
                r#""http://[Filtered]@b.test:80","c@d.test""#,
            ),
            (r#""http://a.test","c:d@e.f""#, r#""http://a.test","c:d@e.f""#),
            ("pg://a:b@c/x://d:e@f/g", "pg://a:[Filtered]@c/x://d:[Filtered]@f/g"),
            ("pg://a:x@y,pg://b:z@w", "pg://a:[Filtered]@y,pg://b:[Filtered]@w"),
            ("http://a.test:80,b.test:80/x", "http://a.test:80,b.test:80/x"),
        ] {
            assert_eq!(logins(text), expected, "{text}");
            assert_eq!(logins(expected), expected, "two times: {text}");
        }
    }

    #[test]
    fn a_login_with_no_scheme_can_have_marks() {
        for (text, expected) in [
            ("root:ab,Zq9xV7pLm3Kd@db.test", "root:[Filtered]@db.test"),
            ("root:a;b=c&d?e#f(g@h@db.test", "root:[Filtered]@db.test"),
            ("to:Zq9xV7pLm3Kd@db.test", "to:[Filtered]@db.test"),
            ("to:ana@mail.b.test redis.cc:55", "to:ana@mail.b.test redis.cc:55"),
            ("to:ana@a.test,eva@b.test", "to:ana@a.test,eva@b.test"),
            ("cc:ana,eva@b.test", "cc:ana,eva@b.test"),
            ("app:hunter@a.test,eva@b.test", "app:[Filtered]@a.test,eva@b.test"),
            ("Mailer::send(ana@b.test)", "Mailer::send(ana@b.test)"),
            ("Mailer::send(7,ana@b.test)", "Mailer::send(7,ana@b.test)"),
            ("log:user=ana@b.test", "log:user=ana@b.test"),
            ("root:x=ana@b.test", "root:[Filtered]@b.test"),
            (
                "10:30:55.123Z,ana@b.test 10:30:55|ana@b.test",
                "10:30:55.123Z,ana@b.test 10:30:55|ana@b.test",
            ),
            ("status:active,owner=ana@b.test", "status:active,owner=ana@b.test"),
            (
                "10:30,ana@b.test db.test:55;ana@b.test",
                "10:30,ana@b.test db.test:55;ana@b.test",
            ),
        ] {
            assert_eq!(logins(text), expected, "{text}");
            assert_eq!(logins(expected), expected, "two times: {text}");
        }
    }

    #[test]
    fn an_encoded_login_is_filtered() {
        for (text, expected) in [
            (
                "pg%3A%2F%2Fapp%3AP%40ss%40db.test%3A55%2Fx",
                "pg%3A%2F%2Fapp%3A[Filtered]%40db.test%3A55%2Fx",
            ),
            (
                "pg%253a%252f%252fapp%253aP%2540ss%2540db%252fx",
                "pg%253a%252f%252fapp%253a[Filtered]%2540db%252fx",
            ),
            (
                "https%3A%2F%2Fana%40a.test%3Apw%40b.test&c=ana%40b.test",
                "https%3A%2F%2F[Filtered]%40b.test&c=ana%40b.test",
            ),
            (
                "pg%3A%2F%2Fapp%3AP%40s%2Fs%22x%23w%40db.test",
                "pg%3A%2F%2Fapp%3A[Filtered]%40db.test",
            ),
            (
                "%7B%22a%22%3A%22http%3A%2F%2Fa.test%22%2C%22b%22%3A%22c%40d.test",
                "%7B%22a%22%3A%22http%3A%2F%2Fa.test%22%2C%22b%22%3A%22c%40d.test",
            ),
            ("app%3AP%40ss%40db.test%3A55", "app%3A[Filtered]%40db.test%3A55"),
            ("app%253AP%2540ss%2540db.test", "app%253A[Filtered]%2540db.test"),
            ("mailto%3Aana%40b.test", "mailto%3Aana%40b.test"),
            (
                "https%3A%2F%2Fa.test%2Fu%2Fana%40b.test",
                "https%3A%2F%2Fa.test%2Fu%2Fana%40b.test",
            ),
            ("u=ana%40b.test", "u=ana%40b.test"),
        ] {
            assert_eq!(encoded_logins(text), expected, "{text}");
            assert_eq!(encoded_logins(expected), expected, "two times: {text}");
        }
    }
}
