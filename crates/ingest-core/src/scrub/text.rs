//! The text rules of the default PII rules: the value patterns, the
//! `key=value` rule and the email rule (rule 5 of `docs/event-model.md`),
//! and the token-like parts of a URL path (rule 6). The rules are the same
//! as `VALUE_PATTERNS`, `KEY_VALUE_PATTERN`, `EMAIL_PATTERN` and
//! `isTokenLike` of `mothtrap-php/src/Scrubber.php`, so the SDKs and the
//! server agree.
//!
//! The `regex` crate has no look-around and no back-references. Two rules
//! of the SDK use them, so this module does that part in code:
//!
//! - The bearer rule checks the token for a digit or a symbol after the
//!   match.
//! - The `key=value` rule checks the character before the match, and lists
//!   the three quote forms of the key as three alternatives.
//!
//! Each regular expression compiles one time, on its first use.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, NoExpand, Regex};

use crate::model::FILTERED;

/// Compiles one constant pattern.
#[expect(
    clippy::expect_used,
    reason = "the patterns are constants, and each scrubber test compiles them"
)]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// The password in the user info of a URL: `scheme://user:password@host`.
static USER_INFO: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)\b([a-z][a-z0-9+.\-]*://[^\s/:@]*):[^\s/@]+@"));

/// A Mothtrap key: `mts_` or `mtp_` (or `rbs_` or `rbp_` of protocol 1.0) and 32 hex characters.
static MOTHTRAP_KEY: LazyLock<Regex> = LazyLock::new(|| compile(r"\b(?:mt|rb)[sp]_[0-9a-f]{32}\b"));

/// A JSON Web Token: two base64url parts that start with `{"`, and a
/// signature.
static JWT: LazyLock<Regex> = LazyLock::new(|| compile(r"\beyJ[A-Za-z0-9_\-]+\.eyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]*"));

/// `Bearer` and a token of 8 or more characters. `bearer` keeps a token with
/// no digit and no symbol, for example `Bearer authentication`.
static BEARER: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)\b(bearer)\s+([A-Za-z0-9._~+/=|\-]{8,})"));

/// A bcrypt hash.
static BCRYPT: LazyLock<Regex> = LazyLock::new(|| compile(r"\$2[abxy]?\$[0-9]{2}\$[./A-Za-z0-9]{22,}"));

/// An Argon2 hash.
static ARGON2: LazyLock<Regex> = LazyLock::new(|| compile(r"\$argon2(?:id|i|d)\$[A-Za-z0-9=,$./+]+"));

/// An email address. It runs after the `key=value` rule.
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}"));

/// `key=value` with no space, `key = 'value'` with a quoted value, and
/// `"key": value` with a quoted key. The key is `dq` (in double quotes),
/// `sq` (in single quotes) or `nq` (no quotes). The value is `quoted` after
/// `sep`, or `bare` after `eq`.
static KEY_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        r#"(?:"(?P<dq>[A-Za-z_][A-Za-z0-9_.\-\[\]]*)""#,
        r#"|'(?P<sq>[A-Za-z_][A-Za-z0-9_.\-\[\]]*)'"#,
        r#"|(?P<nq>[A-Za-z_][A-Za-z0-9_.\-\[\]]*))"#,
        r#"(?:(?P<sep>\s*[=:]\s*)(?P<quoted>"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')"#,
        r#"|(?P<eq>=)(?P<bare>[^\s&,;'"()<>{}\[\]]+))"#,
    ))
});

/// The scheme and the authority at the start of a URL.
static AUTHORITY: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)^[a-z][a-z0-9+.\-]*://[^/]*"));

/// Applies the value patterns, the `key=value` rule and the email rule to
/// free text. `sensitive` is the key rule of the scrubber. Text that does
/// not change is not copied.
pub(super) fn values<'a>(text: &'a str, sensitive: &dyn Fn(&str) -> bool) -> Cow<'a, str> {
    if !may_have_value(text) {
        return Cow::Borrowed(text);
    }
    let text = replace(Cow::Borrowed(text), |text| {
        USER_INFO.replace_all(text, "${1}:[Filtered]@")
    });
    let text = replace(text, |text| MOTHTRAP_KEY.replace_all(text, NoExpand(FILTERED)));
    let text = replace(text, |text| JWT.replace_all(text, NoExpand(FILTERED)));
    let text = replace(text, |text| BEARER.replace_all(text, bearer));
    let text = replace(text, |text| BCRYPT.replace_all(text, NoExpand(FILTERED)));
    let text = replace(text, |text| ARGON2.replace_all(text, NoExpand(FILTERED)));
    let text = replace(text, |text| key_values(text, sensitive));
    replace(text, |text| EMAIL.replace_all(text, NoExpand(FILTERED)))
}

/// Scrubs a URL with no query and no fragment. The rules of `values` apply
/// to the full URL, for example to the password of the user info. Then each
/// part of the path after the authority becomes `[Filtered]` when it is
/// token-like, else it gets `part`. A URL that does not change is not
/// copied.
pub(super) fn url_path<'a>(
    url: &'a str,
    sensitive: &dyn Fn(&str) -> bool,
    part: &dyn Fn(&str) -> String,
) -> Cow<'a, str> {
    let url = values(url, sensitive);
    let start = AUTHORITY.find(&url).map_or(0, |authority| authority.end());
    let (authority, path) = url.split_at(start);
    let mut changed = false;
    let parts: Vec<Cow<'_, str>> = path
        .split('/')
        .map(|segment| {
            let new = if token_like(segment) {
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
fn uuid(part: &str) -> bool {
    part.len() == 36
        && part.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// A fast check: each value pattern needs one of these characters or
/// words, so text with none of them does not change.
fn may_have_value(text: &str) -> bool {
    text.contains(['@', '=', ':', '$'])
        || text.contains("eyJ")
        || text.contains("mt")
        || text.contains("rb")
        || text
            .as_bytes()
            .windows(6)
            .any(|window| window.eq_ignore_ascii_case(b"bearer"))
}

/// Applies one rule. Text that does not change stays as it is.
fn replace<'a>(text: Cow<'a, str>, rule: impl for<'b> Fn(&'b str) -> Cow<'b, str>) -> Cow<'a, str> {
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

/// A character that can be part of a key of the `key=value` rule.
fn key_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-' | '[' | ']')
}

/// The `key=value` rule. A match starts only after a character that cannot
/// be part of a key, so `xpassword=1` is one key and `9password=1` is no
/// key. "key: value" with no quotes is often prose, for example
/// `code: 'E1'`, so it stays.
fn key_values<'a>(text: &'a str, sensitive: &dyn Fn(&str) -> bool) -> Cow<'a, str> {
    let mut output: Option<String> = None;
    let mut copied = 0;
    let mut start = 0;
    while start <= text.len() {
        let Some(captures) = KEY_VALUE.captures_at(text, start) else {
            break;
        };
        let Some(whole) = captures.get(0) else {
            break;
        };
        let before = text.get(..whole.start()).and_then(|before| before.chars().next_back());
        if before.is_some_and(key_char) {
            // Each position in this run of key characters, and the
            // character after the run, also follows a key character. So the
            // search goes on after them, and the rule stays linear.
            let rest = text.get(whole.start()..).unwrap_or_default();
            let run = rest.find(|c: char| !key_char(c)).unwrap_or(rest.len());
            let next = rest.get(run..).and_then(|after| after.chars().next());
            start = whole.start() + run + next.map_or(1, char::len_utf8);
            continue;
        }
        if let Some(replacement) = key_value(&captures, sensitive) {
            let out = output.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(text.get(copied..whole.start()).unwrap_or_default());
            out.push_str(&replacement);
            copied = whole.end();
        }
        start = whole.end().max(whole.start() + 1);
    }
    match output {
        Some(mut out) => {
            out.push_str(text.get(copied..).unwrap_or_default());
            Cow::Owned(out)
        }
        None => Cow::Borrowed(text),
    }
}

/// The replacement of one `key=value` match, or `None` when the match
/// stays.
fn key_value(captures: &Captures<'_>, sensitive: &dyn Fn(&str) -> bool) -> Option<String> {
    let (quote, key) = if let Some(key) = captures.name("dq") {
        ("\"", key.as_str())
    } else if let Some(key) = captures.name("sq") {
        ("'", key.as_str())
    } else {
        ("", captures.name("nq")?.as_str())
    };
    let separator = captures.name("sep").map_or("", |m| m.as_str());
    let prose = quote.is_empty() && separator.trim() == ":";
    if prose || !sensitive(key) {
        return None;
    }
    if captures.name("eq").is_some() {
        return Some(format!("{quote}{key}{quote}={FILTERED}"));
    }
    let value_quote = captures
        .name("quoted")
        .and_then(|value| value.as_str().get(..1))
        .unwrap_or_default();
    Some(format!(
        "{quote}{key}{quote}{separator}{value_quote}{FILTERED}{value_quote}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sensitive(key: &str) -> bool {
        ["password", "token", "code"].iter().any(|word| key.contains(word))
    }

    fn scrub(text: &str) -> String {
        values(text, &sensitive).into_owned()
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
        // A key starts after a character that cannot be part of a key.
        assert_eq!(scrub("9password=x"), "9password=x");
        assert_eq!(scrub("a.b-password=x"), "a.b-password=[Filtered]");
        // The filtered value does not match again.
        assert_eq!(scrub("password=[Filtered]"), "password=[Filtered]");
    }

    #[test]
    fn an_email_is_filtered() {
        assert_eq!(
            scrub("Duplicate entry 'ana.lopez+x@mail.example.com' for key"),
            "Duplicate entry '[Filtered]' for key"
        );
        assert_eq!(scrub("ana at example dot com"), "ana at example dot com");
        assert_eq!(scrub("@channel hello"), "@channel hello");
    }

    #[test]
    fn text_with_no_match_is_not_copied() {
        assert!(matches!(values("plain text 42", &sensitive), Cow::Borrowed(_)));
        assert!(matches!(values("time 10:40 ok", &sensitive), Cow::Borrowed(_)));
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

    #[test]
    fn the_key_value_rule_is_linear() {
        // A long run of key characters where no key can start.
        let text = format!("9{}=x", "a".repeat(200_000));
        let started = std::time::Instant::now();
        assert_eq!(values(&text, &sensitive), text);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }
}
