//! The path of a webhook. A person who knows the URL can send messages, so
//! the path is a secret. The host stays.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::text::{Edits, compile};
use crate::model::FILTERED;

/// The text that a match of `START` needs.
pub(super) static HINT: LazyLock<Regex> = LazyLock::new(|| compile(r"(?i)hook|telegram\.org|/services\\*/T[A-Z0-9]"));

/// The part of the URL that stays, in one of the groups. The secret comes after it. In JSON text, a
/// `/` can have backslashes before it, and in a query it can be `%2F`.
static START: LazyLock<Regex> = LazyLock::new(|| {
    // `@` is the start of the host, `~` is one or more slashes, and `^` is the port.
    let pattern = concat!(
        r"(?i)(?:(@hooks\.slack\.com^~(?:services|workflows|triggers)~)",
        // The path of Slack with no host.
        r"|(/services~)T[A-Z0-9]{7,}~B[A-Z0-9]{7,}~[A-Z0-9]{16}",
        r"|(@discord(?:app)?\.com^~api~(?:v[0-9]+~)?webhooks~)",
        // The path of Discord with no host.
        r"|(/api~(?:v[0-9]+~)?webhooks~)[0-9]{15,20}~[A-Z0-9_\-]{30}",
        r"|(@hook\.(?:[a-z0-9\-]+\.)*(?:make|integromat)\.com^~)",
        r"|(@hooks\.zapier\.com^~hooks~)",
        r"|(@api\.telegram\.org^~(?:file~)?bot)",
        r"|(\.webhook\.office\.com^~)",
        r"|(@outlook\.office(?:365)?\.com^~webhook~))",
    );
    compile(
        &pattern
            .replace('@', r"(?:\b|%2F)")
            .replace('~', r"(?:\\*/|%2F)+")
            .replace('^', "(?::[0-9]+)?"),
    )
});

/// The group of `START` for Telegram. The method after the token stays.
const TELEGRAM: usize = 7;

/// Filters the path of each webhook.
pub(super) fn paths(text: &str) -> Cow<'_, str> {
    let mut edits = Edits::new(text);
    let mut index = 0;
    while let Some(found) = START.captures_at(text, index) {
        let Some((group, kept)) = (1..found.len()).find_map(|group| Some((group, found.get(group)?))) else {
            break;
        };
        let start = kept.end();
        let end = path_end(text, start, group == TELEGRAM);
        // The text goes forward, also after an empty path.
        index = end.max(start);
        if end > start {
            edits.replace(start, end, FILTERED);
        }
    }
    edits.finish()
}

/// The end of the path that starts at `start`. With `one_part`, it is the end of
/// the first part of the path. A mark at the end is a part of the sentence.
fn path_end(text: &str, start: usize, one_part: bool) -> usize {
    let rest = text.get(start..).unwrap_or_default();
    let mut end = 0;
    let bytes = rest.as_bytes();
    while let Some(&byte) = bytes.get(end) {
        let escapes = bytes.get(end..).unwrap_or_default();
        match byte {
            b'\\' => {
                let slashes = escapes.iter().take_while(|&&byte| byte == b'\\').count();
                if one_part || escapes.get(slashes) != Some(&b'/') {
                    break;
                }
                end += slashes;
            }
            b'/' if one_part => break,
            b'%' if one_part && escapes.get(1..3).is_some_and(|hex| hex.eq_ignore_ascii_case(b"2F")) => break,
            b'"' | b'\'' | b'`' | b'<' | b'>' | b'?' | b'#' | b'&' | b',' | b';' | b'(' | b')' | b'[' | b']' | b'{'
            | b'}' | b'|' => break,
            byte if byte.is_ascii_whitespace() || byte.is_ascii_control() => break,
            _ => end += 1,
        }
    }
    let path = rest.get(..end).unwrap_or_default();
    start + path.trim_end_matches(['.', ':', '!']).len()
}

#[cfg(test)]
mod tests {
    use super::{HINT, paths};

    #[test]
    fn the_host_of_a_webhook_stays() {
        for (text, expected) in [
            ("(https://hook.make.com/abc).", "(https://hook.make.com/[Filtered])."),
            ("https://hook.make.com/ is down", "https://hook.make.com/ is down"),
            (
                "u=https%3A%2F%2Fapi.telegram.org%2Fbot1%3AAA%2Fgetme&b=1",
                "u=https%3A%2F%2Fapi.telegram.org%2Fbot[Filtered]%2Fgetme&b=1",
            ),
            (
                "https://API.telegram.org:443/file/bot1:AA/a.jpg",
                "https://API.telegram.org:443/file/bot[Filtered]/a.jpg",
            ),
            ("https://hook.make.com/[Filtered]", "https://hook.make.com/[Filtered]"),
            (
                "https://outlook.office.com/webhook/a@b/c https://hook.make.com/a?b=1",
                "https://outlook.office.com/webhook/[Filtered] https://hook.make.com/[Filtered]?b=1",
            ),
            ("/services/Tax/Billing/run", "/services/Tax/Billing/run"),
        ] {
            assert!(!text.contains("[Filtered]") || text == expected);
            assert_eq!(paths(text), expected, "{text}");
            assert!(HINT.is_match(text), "{text}");
        }
    }
}
