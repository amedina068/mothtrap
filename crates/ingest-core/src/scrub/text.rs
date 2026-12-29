//! The value rules of the default PII rules (rule 5 of
//! `docs/event-model.md`): the known forms of a token, a private key, an
//! email address and the password of a URL. This module also has the
//! token-like parts of a URL path (rule 6). The rules are the same as
//! `VALUE_PATTERNS` of `mothtrap-php/src/Scrubber.php`, so the SDKs and the
//! server agree.
//!
//! The `regex` crate has no look-around, so this module does that part in
//! code. Each regular expression compiles one time, on its first use.
//!
//! The text comes from unknown people. So each rule reads a character a
//! fixed number of times, and the loop of a rule never reads a text again
//! after a match that it did not use.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, NoExpand, Regex};

use super::keys::{self, Place};
use super::work::{Source, Work};
use super::{Rules, cards, fields, logins, webhooks};
use crate::model::FILTERED;

/// Compiles one constant pattern.
#[expect(
    clippy::expect_used,
    reason = "the patterns are constants, and each scrubber test compiles them"
)]
pub(super) fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// The password in the user info of a URL: `scheme://user:password@host`.
/// In JSON text, each `/` can have backslashes before it.
static USER_INFO: LazyLock<Regex> =
    LazyLock::new(|| compile(r"(?i)\b([a-z][a-z0-9+.\-]*:\\*/\\*/[^\s/:@]*):[^\s/@]+@"));

/// A JSON Web Token: two base64url parts that start with `{"`, and a
/// signature.
static JWT: LazyLock<Regex> = LazyLock::new(|| compile(r"\beyJ[A-Za-z0-9_\-]+\.eyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]*"));

/// `Bearer` and a token of 8 or more characters. `bearer` keeps a token with
/// no digit and no symbol, for example `Bearer authentication`.
static BEARER: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)\b(bearer)\s+([A-Za-z0-9._~+/=|\-]{8,})"));

/// `Basic` and base64 text. `basic` keeps a text that is not
/// `user:password`.
static BASIC: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)\b(basic\s+)([A-Za-z0-9+/]{2,}={0,2})"));

/// The hash of a password: bcrypt and Argon2.
static HASH: LazyLock<Regex> =
    LazyLock::new(|| compile(r"\$2[abxy]?\$[0-9]{2}\$[./A-Za-z0-9]{22,}|\$argon2(?:id|i|d)\$[A-Za-z0-9=,$./+]+"));

/// The tokens with a fixed start.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        // Mothtrap: `mts_` and `mtp_`, and `rbs_` and `rbp_` of protocol 1.0.
        r"\b(?:(?:mt|rb)[sp]_[0-9a-f]{32}\b",
        // AWS.
        r"|(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r"|(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{10,}",
        r"|whsec_[A-Za-z0-9+/=]{16,}",
        r"|gh[pousr]_[A-Za-z0-9]{36,}",
        r"|github_pat_[A-Za-z0-9_]{22,}",
        r"|glpat-[A-Za-z0-9_\-]{20,}",
        r"|xox[abeoprs]-[A-Za-z0-9\-]{10,}",
        r"|xapp-[0-9]-[A-Za-z0-9\-]{10,}",
        r"|sk-(?:(?:proj|ant|svcacct|admin)-[A-Za-z0-9_\-]{20,}|[A-Za-z0-9]{32,})",
        r"|AIza[0-9A-Za-z_\-]{35}",
        // A Laravel key of 32 or 16 bytes.
        r"|base64:(?:[A-Za-z0-9+/]{43}=|[A-Za-z0-9+/]{22}==))",
    ))
});

/// The token of a Telegram bot. v0.10.0 did not have this rule, so it is not a
/// part of `TOKEN`.
static BOT_TOKEN: LazyLock<Regex> = LazyLock::new(|| compile(r"\b[0-9]{8,12}:AA[A-Za-z0-9_\-]{33}"));

/// The text that a match of `TOKEN` needs. A search for it is faster than
/// the search for a match.
static TOKEN_HINT: LazyLock<Regex> = LazyLock::new(|| {
    compile("[sp]_|AKIA|ASIA|k_live_|k_test_|whsec_|gh[our]_|github_pat_|glpat-|xox|xapp-|sk-|AIza|base64:")
});

/// The start line of a private key in PEM form.
static PEM_BEGIN: LazyLock<Regex> = LazyLock::new(|| compile(r"-----BEGIN [A-Z0-9 ]{0,40}PRIVATE KEY(?: BLOCK)?-----"));

/// The line after the body of a private key.
static PEM_LINE: LazyLock<Regex> =
    LazyLock::new(|| compile(r"-----(?:END [A-Z0-9 ]{0,40}PRIVATE KEY(?: BLOCK)?-----|BEGIN )"));

/// The first characters of the body of a private key with no END line. The lines of an encrypted key and
/// of a PGP key can come before the body, for example `DEK-Info: AES-256-CBC,0A1B`. The second part is a
/// body that a size limit cut after some characters.
static PEM_BODY: LazyLock<Regex> = LazyLock::new(|| {
    const HEADER: &str = "(?i:proc-type|dek-info|version|comment|hash|charset|messageid):";
    // `InvalidKeyException:` is the start of a message.
    let body = format!("(?:{HEADER}(?s:.*?))?[A-Za-z0-9+/=]{{16,}}(?:[^A-Za-z0-9+/=:]|$)");
    let cut = format!(r"(?:{HEADER}(?s:.*)(?:[\n\r]|\\+[nr]))?[A-Za-z0-9+/=]+(?:\.\.\.|…)$");
    compile(&format!(r#"^(?:[\s:;,"'`+>|*#]|\\+[nr])*(?:{body}|{cut})"#))
});

/// `PEM_BODY` of v0.10.0, for the hash of the grouping.
static PEM_BODY_FOR_HASH: LazyLock<Regex> = LazyLock::new(|| compile(r"^(?:\s|\\+[nr])*[A-Za-z0-9+/=]{16}"));

/// An email address. It runs after the rules for a key with a value.
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}"));

/// The host of an email address.
static EMAIL_HOST: LazyLock<Regex> = LazyLock::new(|| compile(r"^[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}"));

/// The scheme and the authority at the start of a URL.
static AUTHORITY: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)^[a-z][a-z0-9+.\-]*://[^/]*"));

/// The characters of a text. Most rules need one of the characters, so the
/// scrubber does not run a rule on a text that cannot match.
#[derive(Clone, Copy)]
struct Marks(u8);

impl Marks {
    const AT: u8 = 1;
    const FIELD: u8 = 2;
    const DOLLAR: u8 = 4;
    const JOIN: u8 = 8;
    const TAG: u8 = 16;
    const PERCENT: u8 = 32;
    const COLON: u8 = 64;

    fn of(text: &str) -> Self {
        Self(text.bytes().fold(0, |marks, byte| {
            marks
                | match byte {
                    b'@' => Self::AT,
                    b'=' => Self::FIELD,
                    b':' => Self::FIELD | Self::COLON,
                    b'$' => Self::DOLLAR,
                    b'-' | b'_' => Self::JOIN,
                    b'<' => Self::TAG,
                    b'%' => Self::PERCENT,
                    _ => 0,
                }
        }))
    }

    fn has(self, mark: u8) -> bool {
        self.0 & mark != 0
    }
}

/// Applies the value rules, the rules for a key with a value, the email rule
/// and the card rule to free text. `parent` is the key that has the text.
/// Text that does not change is not copied.
///
/// A text for the hash of the grouping gets the rules of v0.10.0, so each
/// other rule needs a check of the place.
pub(super) fn values<'a>(text: &'a str, parent: &str, rules: Rules<'_>) -> Cow<'a, str> {
    let marks = Marks::of(text);
    let is_new = rules.place != Place::Hash;
    let mut text = Cow::Borrowed(text);
    if is_new && webhooks::HINT.is_match(&text) {
        text = replace(text, webhooks::paths);
    }
    if is_new && webhooks::QUERY_HOST.is_match(&text) {
        text = replace(text, webhooks::queries);
    }
    let has_address = is_new && marks.has(Marks::AT) && marks.has(Marks::COLON);
    let has_encoded_address = is_new && marks.has(Marks::PERCENT) && has_encoded_mark(&text);
    if has_address {
        text = replace(text, logins::of_urls);
    }
    if has_encoded_address {
        text = replace(text, logins::of_encoded_urls);
    }
    if marks.has(Marks::AT) && marks.has(Marks::COLON) {
        text = replace(text, |text| USER_INFO.replace_all(text, "${1}:[Filtered]@"));
    }
    if is_new && marks.has(Marks::COLON) && text.contains(":AA") {
        text = replace(text, |text| BOT_TOKEN.replace_all(text, NoExpand(FILTERED)));
    }
    if text.contains("eyJ") {
        text = replace(text, |text| JWT.replace_all(text, NoExpand(FILTERED)));
    }
    if TOKEN_HINT.is_match(&text) {
        text = replace(text, |text| TOKEN.replace_all(text, NoExpand(FILTERED)));
    }
    if has_word(&text, b"bearer") {
        text = replace(text, |text| BEARER.replace_all(text, bearer));
    }
    if marks.has(Marks::DOLLAR) {
        text = replace(text, |text| HASH.replace_all(text, NoExpand(FILTERED)));
    }
    if marks.has(Marks::JOIN) && text.contains("PRIVATE KEY") {
        text = replace(text, if is_new { private_keys } else { private_keys_for_hash });
    }
    if marks.has(Marks::FIELD) {
        text = replace(text, |text| fields::fields(text, parent, 0, rules));
    }
    if marks.has(Marks::TAG) && text.contains("</") {
        text = replace(text, |text| fields::tags(text, rules));
    }
    if has_word(&text, b"basic") {
        text = replace(text, |text| BASIC.replace_all(text, basic));
    }
    if marks.has(Marks::JOIN) && text.contains("--") {
        text = replace(text, |text| fields::options(text, rules));
    }
    if has_address {
        text = replace(text, logins::of_hosts);
    }
    if has_encoded_address {
        text = replace(text, logins::of_encoded_hosts);
    }
    if !is_new {
        if marks.has(Marks::AT) {
            text = replace(text, |text| EMAIL.replace_all(text, NoExpand(FILTERED)));
        }
        if marks.has(Marks::PERCENT) && text.contains("%40") {
            text = replace(text, |text| encoded_emails(text, "%40"));
        }
    } else if rules.hides_emails {
        text = replace(text, emails);
    }
    if is_new {
        let is_phone = text.len() >= cards::PHONE_DIGITS && keys::is_phone_id(parent);
        replace(text, |text| cards::filter_cards(text, is_phone, rules.of_user))
    } else {
        replace(text, cards::filter_cards_for_hash)
    }
}

/// True for `%40` and `%2540`: an `@` in text that is encoded one or two times.
fn has_encoded_mark(text: &str) -> bool {
    text.contains("%40") || text.contains("%2540")
}

/// Filters each email address, also in percent-encoded text. The project switch "Hide email
/// addresses" uses it.
pub(super) fn emails(text: &str) -> Cow<'_, str> {
    let mut result = Cow::Borrowed(text);
    if text.contains('@') {
        result = replace(result, |text| EMAIL.replace_all(text, NoExpand(FILTERED)));
    }
    for mark in ["%40", "%2540"] {
        if result.contains(mark) {
            result = replace(result, |text| encoded_emails(text, mark));
        }
    }
    result
}

/// Scrubs a URL with no query and no fragment. The rules of `values` apply
/// to the full URL, for example to the password of the user info. Then each
/// part of the path after the authority becomes `[Filtered]` when it is
/// token-like, else it gets `part`. `is_usual` tells that the part at an index is
/// not a token, because the route gives it a name such as `slug`. A URL that
/// does not change is not copied.
pub(super) fn url_path<'a>(
    url: &'a str,
    rules: Rules<'_>,
    is_usual: impl Fn(usize) -> bool,
    part: &dyn Fn(&str) -> String,
) -> Cow<'a, str> {
    let url = values(url, "", rules);
    let start = path_start(&url);
    let (authority, path) = url.split_at(start);
    let mut changed = false;
    let parts: Vec<Cow<'_, str>> = path
        .split('/')
        .enumerate()
        .map(|(index, segment)| {
            let new = if token_like(segment) && !is_usual(index) {
                FILTERED.to_owned()
            } else {
                part(segment)
            };
            if new == segment {
                Cow::Borrowed(segment)
            } else {
                changed = true;
                Cow::Owned(new)
            }
        })
        .collect();
    if !changed {
        return url;
    }
    let mut scrubbed = String::with_capacity(url.len());
    scrubbed.push_str(authority);
    scrubbed.push_str(&parts.join("/"));
    Cow::Owned(scrubbed)
}

/// A path part is token-like when it has 32 or more characters of
/// `[A-Za-z0-9_-]`, at least one digit, three or fewer `-` and `_`, and is
/// not a UUID. A shorter token stays.
pub(super) fn token_like(part: &str) -> bool {
    part.len() >= 32
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        && part.bytes().any(|byte| byte.is_ascii_digit())
        && part.bytes().filter(|byte| matches!(byte, b'-' | b'_')).count() <= 3
        && !uuid(part)
}

/// True for a UUID in its text form with hyphens.
pub(super) fn uuid(part: &str) -> bool {
    part.len() == 36
        && part.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// Applies one rule. Text that does not change stays as it is.
pub(super) fn replace<'a>(text: Cow<'a, str>, rule: impl for<'b> Fn(&'b str) -> Cow<'b, str>) -> Cow<'a, str> {
    let changed = match rule(&text) {
        Cow::Owned(changed) => Some(changed),
        Cow::Borrowed(_) => None,
    };
    changed.map_or(text, Cow::Owned)
}

/// The replacement of a bearer match: the token becomes `[Filtered]` when
/// it has a digit or a symbol.
fn bearer(captures: &Captures<'_>) -> String {
    let whole = captures.get(0).map_or("", |m| m.as_str());
    let word = captures.get(1).map_or("", |m| m.as_str());
    let token = captures.get(2).map_or("", |m| m.as_str());
    if token
        .bytes()
        .any(|byte| byte.is_ascii_digit() || b"._~+/=|-".contains(&byte))
    {
        format!("{word} {FILTERED}")
    } else {
        whole.to_owned()
    }
}

/// True when the text has the lowercase ASCII word, in any case.
fn has_word(text: &str, word: &[u8]) -> bool {
    let first = word.first().copied().unwrap_or_default();
    text.as_bytes()
        .windows(word.len())
        .any(|window| window.first().is_some_and(|byte| byte | 0x20 == first) && window.eq_ignore_ascii_case(word))
}

/// The replacement of a `BASIC` match: the text becomes `[Filtered]` when it
/// is the base64 form of `user:password`.
fn basic(captures: &Captures<'_>) -> String {
    let word = captures.get(1).map_or("", |m| m.as_str());
    let encoded = captures.get(2).map_or("", |m| m.as_str());
    let user = base64(encoded).and_then(|bytes| String::from_utf8(bytes).ok());
    if user.is_some_and(|user| user.contains(':') && !user.contains(char::is_control)) {
        format!("{word}{FILTERED}")
    } else {
        format!("{word}{encoded}")
    }
}

/// Decodes base64 text. The padding can be absent.
fn base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let mut buffer = 0_u32;
    let mut bits = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6 | u32::from(value)) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from(buffer >> bits & 0xFF).ok()?);
        }
    }
    Some(bytes)
}

/// Filters each private key in PEM form, also when its end is cut. A text
/// about the start line stays. The body of a key ends at the next `BEGIN`
/// line, so the loop reads each part one time.
pub(super) fn private_keys(text: &str) -> Cow<'_, str> {
    keys_with_body(text, |body| PEM_BODY.is_match(body) || has_key_characters(body))
}

fn private_keys_for_hash(text: &str) -> Cow<'_, str> {
    keys_with_body(text, |body| PEM_BODY_FOR_HASH.is_match(body))
}

/// True for a text with a part of a key in it. Each line can have other text before the key, for example
/// the time of a log. A part of a key has 16 or more base64 characters, with an uppercase letter, a
/// lowercase letter and a digit. A path such as `/etc/ssl/private/server` is not a part of a key.
fn has_key_characters(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '+' | '/' | '='))
        .any(|part| {
            part.len() >= 16
                && !part.starts_with('/')
                && part.bytes().any(|byte| byte.is_ascii_uppercase())
                && part.bytes().any(|byte| byte.is_ascii_lowercase())
                && part.bytes().any(|byte| byte.is_ascii_digit())
        })
}

/// Filters each key from its start line to its END line. When it has no END line, `is_body` tells if the
/// text after the start line is the body of a key.
fn keys_with_body(text: &str, is_body: impl Fn(&str) -> bool) -> Cow<'_, str> {
    let work = Work::of(text);
    let bytes = Source::new(text, &work);
    let mut edits = Edits::new(text);
    let mut start = 0;
    while let Some(begin) = PEM_BEGIN.find_at(text, start) {
        let line = PEM_LINE.find_at(text, begin.end());
        bytes.count(line.map_or(text.len(), |line| line.end()) - start);
        if bytes.is_over() {
            edits.replace(start, text.len(), FILTERED);
            break;
        }
        let end = match line {
            Some(line) if line.as_str().starts_with("-----END") => line.end(),
            line => {
                let end = line.map_or(text.len(), |line| line.start());
                let body = text.get(begin.end()..end).unwrap_or_default();
                if !is_body(body) {
                    start = begin.end();
                    continue;
                }
                end
            }
        };
        edits.replace(begin.start(), end, FILTERED);
        start = end;
    }
    edits.finish()
}

/// The index of the path in a URL: after the scheme and the authority.
pub(super) fn path_start(url: &str) -> usize {
    AUTHORITY.find(url).map_or(0, |authority| authority.end())
}

/// Filters each email address with `mark` in place of `@`: `%40` or `%2540`.
fn encoded_emails<'a>(text: &'a str, mark: &str) -> Cow<'a, str> {
    let work = Work::of(text);
    let bytes = Source::new(text, &work);
    let mut edits = Edits::new(text);
    let mut start = 0;
    while let Some(found) = text.get(start..).and_then(|rest| rest.find(mark)) {
        let at = start + found;
        let name = bytes.back(start, at, |byte| {
            byte.is_ascii_alphanumeric() || b"._%+-".contains(&byte)
        });
        let host = at + mark.len();
        bytes.count(found + bytes.run(host, |byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte)));
        if bytes.is_over() {
            edits.replace(start, text.len(), FILTERED);
            break;
        }
        start = host;
        if name == 0 {
            continue;
        }
        if let Some(host) = text.get(start..).and_then(|rest| EMAIL_HOST.find(rest)) {
            start += host.end();
            edits.replace(at - name, start, FILTERED);
        }
    }
    edits.finish()
}

/// The changes of one rule to a text. The text is copied only when the rule
/// changes it.
pub(super) struct Edits<'a> {
    text: &'a str,
    output: Option<String>,
    copied: usize,
}

impl<'a> Edits<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            text,
            output: None,
            copied: 0,
        }
    }

    /// Puts `new` in place of the bytes from `start` to `end`. The changes
    /// must come in the order of the text.
    pub(super) fn replace(&mut self, start: usize, end: usize, new: &str) {
        let output = self
            .output
            .get_or_insert_with(|| String::with_capacity(self.text.len() + FILTERED.len()));
        output.push_str(self.text.get(self.copied..start).unwrap_or_default());
        output.push_str(new);
        self.copied = end;
    }

    pub(super) fn finish(self) -> Cow<'a, str> {
        match self.output {
            Some(mut output) => {
                output.push_str(self.text.get(self.copied..).unwrap_or_default());
                Cow::Owned(output)
            }
            None => Cow::Borrowed(self.text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrub::Scrubber;

    fn scrub(text: &str) -> String {
        Scrubber::defaults().rules(Place::Data).text(text, "").into_owned()
    }

    #[test]
    fn user_info_loses_its_password() {
        assert_eq!(
            scrub("connect to postgres://app:hunter2@db:5432/app failed"),
            "connect to postgres://app:[Filtered]@db:5432/app failed"
        );
        // No password, no change. The host stays.
        assert_eq!(
            scrub("see https://example.com:8080/a"),
            "see https://example.com:8080/a"
        );
    }

    #[test]
    fn a_mothtrap_key_is_filtered() {
        for prefix in ["mts_", "mtp_", "rbs_", "rbp_"] {
            let key = format!("{prefix}{}", "0123456789abcdef".repeat(2));
            assert_eq!(scrub(&format!("key {key} is bad")), "key [Filtered] is bad", "{prefix}");
        }
        // 31 hex characters are not a key.
        assert_eq!(
            scrub("rbs_0123456789abcdef0123456789abcde"),
            "rbs_0123456789abcdef0123456789abcde"
        );
    }

    /// An issue keeps its hash, so the text for the hash has the rule of v0.10.0.
    #[test]
    fn the_hash_text_of_an_encrypted_key_does_not_change() {
        let key = "bad key -----BEGIN RSA PRIVATE\u{20}KEY-----\nDEK-Info: AES-256-CBC,00\n\nNotARealKeyNotARealKey";
        assert_eq!(scrub(key), "bad key [Filtered]");
        assert_eq!(Scrubber::defaults().rules(Place::Hash).text(key, ""), key);
    }

    #[test]
    fn a_jwt_is_filtered() {
        assert_eq!(
            scrub("got eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl here"),
            "got [Filtered] here"
        );
        // One part only is not a JWT.
        assert_eq!(scrub("eyJhbGciOiJIUzI1NiJ9 only"), "eyJhbGciOiJIUzI1NiJ9 only");
    }

    #[test]
    fn a_bearer_token_is_filtered() {
        assert_eq!(
            scrub("Authorization: Bearer abc.def-123456"),
            "Authorization: Bearer [Filtered]"
        );
        assert_eq!(scrub("bearer 0123456789"), "bearer [Filtered]");
        // A word with no digit and no symbol is prose.
        assert_eq!(scrub("Bearer authentication failed"), "Bearer authentication failed");
        // Too short.
        assert_eq!(scrub("Bearer a1"), "Bearer a1");
    }

    #[test]
    fn password_hashes_are_filtered() {
        assert_eq!(
            scrub("hash $2y$10$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ012 ok"),
            "hash [Filtered] ok"
        );
        assert_eq!(
            scrub("hash $argon2id$v=19$m=65536,t=4,p=1$c2FsdA$aGFzaA ok"),
            "hash [Filtered] ok"
        );
        // A price is not a hash.
        assert_eq!(scrub("costs $2 or $10"), "costs $2 or $10");
    }

    #[test]
    fn the_value_of_a_sensitive_key_is_filtered() {
        assert_eq!(scrub("login password=hunter2 for x"), "login password=[Filtered] for x");
        assert_eq!(
            scrub(r#"{"password": "a \"b\" c", "user": "ana"}"#),
            r#"{"password": "[Filtered]", "user": "ana"}"#
        );
        assert_eq!(scrub("token = 'abc' and"), "token = '[Filtered]' and");
        assert_eq!(scrub("'token':'abc'"), "'token':'[Filtered]'");
        // A key that is not sensitive stays.
        assert_eq!(scrub("page=2&sort=name"), "page=2&sort=name");
        // "key: value" with no quotes is prose.
        assert_eq!(scrub("code: 'E1' failed"), "code: 'E1' failed");
        // A key can start with a digit.
        assert_eq!(scrub("9password=x"), "9password=[Filtered]");
        assert_eq!(scrub("a.b-password=x"), "a.b-password=[Filtered]");
        // The filtered value does not match again.
        assert_eq!(scrub("password=[Filtered]"), "password=[Filtered]");
    }

    #[test]
    fn an_email_is_filtered_with_the_switch() {
        let text = "Duplicate entry 'ana@example.com' for key";
        assert_eq!(scrub(text), text);

        let scrubber = Scrubber::defaults().with_hidden_emails(true);
        let scrub = |text| scrubber.rules(Place::Data).text(text, "").into_owned();
        assert_eq!(
            scrub("Duplicate entry 'ana.lopez+x@mail.example.com' for key"),
            "Duplicate entry '[Filtered]' for key"
        );
        assert_eq!(scrub("ana at example dot com"), "ana at example dot com");
        assert_eq!(scrub("@channel hello"), "@channel hello");
    }

    #[test]
    fn text_with_no_match_is_not_copied() {
        let scrubber = Scrubber::defaults();
        for text in [
            "plain text 42",
            "time 10:40 ok",
            "a-b_c <b> 100% $5 --x",
            r#"{"id":1,"body":"{\"a\":\"b\"}"}"#,
        ] {
            let rules = scrubber.rules(Place::Data);
            assert!(matches!(values(text, "", rules), Cow::Borrowed(_)), "{text}");
        }
    }

    #[test]
    fn token_like_path_parts() {
        assert!(token_like("a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6"));
        assert!(token_like("Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5MDEy_ab"));
        // A UUID stays, in lowercase and in uppercase.
        assert!(!token_like("0f9c3b52-7a1e-4d3c-9b8a-1c2d3e4f5a6b"));
        assert!(!token_like("0F9C3B52-7A1E-4D3C-9B8A-1C2D3E4F5A6B"));
        // Too short, no digit, many hyphens, or a dot.
        assert!(!token_like("a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d"));
        assert!(!token_like("abcdefghijklmnopqrstuvwxyzabcdefgh"));
        assert!(!token_like("how-to-reset-a-password-in-2026-quickly"));
        assert!(!token_like("file.name.with.dots.0123456789abcdef"));
    }
}
