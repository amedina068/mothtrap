//! Half of a surrogate pair in JSON text.
//!
//! JSON writes an emoji as two escapes, for example `\ud83d\ude00`. An SDK
//! that cuts a text between them sends `\ud83d` alone. The JSON parser
//! refuses this escape, so the worker cannot read the event. The escape of
//! U+FFFD has the same length, so the change needs no copy of the text.

use std::ops::Range;
use std::sync::LazyLock;

use regex::bytes::Regex;

/// An escape of a surrogate. A text without it needs no more work.
#[expect(clippy::expect_used, reason = "the pattern is a constant, and each test uses it")]
static SURROGATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\u[dD][89a-fA-F]").expect("the pattern is correct"));

/// The escape in place of half of a pair.
const REPLACEMENT: &[u8; 6] = br"\ufffd";

/// The index of the first escape that is half of a surrogate pair.
#[must_use]
pub fn first_half(json: &[u8]) -> Option<usize> {
    if SURROGATE.is_match(json) {
        next_half(json, 0)
    } else {
        None
    }
}

/// Puts the escape of U+FFFD in place of each half of a surrogate pair. A
/// correct pair and the text `\\ud83d` do not change.
pub fn replace_halves(json: &mut [u8]) {
    let mut index = first_half(json);
    while let Some(at) = index {
        if let Some(escape) = json.get_mut(escape_at(at)) {
            escape.copy_from_slice(REPLACEMENT);
        }
        index = next_half(json, at + REPLACEMENT.len());
    }
}

fn escape_at(at: usize) -> Range<usize> {
    at..at + REPLACEMENT.len()
}

/// `start` is not in an escape. A backslash in JSON text always starts an
/// escape, so the scan reads the escapes one by one.
fn next_half(json: &[u8], start: usize) -> Option<usize> {
    let mut index = start;
    loop {
        let at = index + json.get(index..)?.iter().position(|&byte| byte == b'\\')?;
        index = match unit(json, at) {
            Some(0xD800..=0xDBFF) if matches!(unit(json, at + 6), Some(0xDC00..=0xDFFF)) => at + 12,
            Some(0xD800..=0xDFFF) => return Some(at),
            _ => at + 2,
        };
    }
}

/// The number of the escape `\uXXXX` at this index.
fn unit(json: &[u8], at: usize) -> Option<u32> {
    let digits = json.get(escape_at(at))?.strip_prefix(br"\u")?;
    digits.iter().try_fold(0, |number, &digit| {
        char::from(digit).to_digit(16).map(|digit| number * 16 + digit)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replaced(json: &str) -> String {
        let mut bytes = json.as_bytes().to_vec();
        replace_halves(&mut bytes);
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn each_half_of_a_pair_becomes_the_replacement_character() {
        for (json, expected) in [
            (r#""\ud83d""#, r#""\ufffd""#),
            (r#""\uD83D x""#, r#""\ufffd x""#),
            (r#""\ude00\ud83d""#, r#""\ufffd\ufffd""#),
            (r#""\ud83d\ud83d\ude00""#, r#""\ufffd\ud83d\ude00""#),
            (r#""\ud83d\u0041""#, r#""\ufffd\u0041""#),
            (r#""\ud83d\n""#, r#""\ufffd\n""#),
            (r#""\\\ud83d""#, r#""\\\ufffd""#),
            (r#"{"a\ud83d":1}"#, r#"{"a\ufffd":1}"#),
        ] {
            assert_eq!(replaced(json), expected, "{json}");
            assert!(
                serde_json::from_str::<serde_json::Value>(expected).is_ok(),
                "{expected}"
            );
        }
    }

    #[test]
    fn a_correct_text_does_not_change() {
        for json in [
            r#""\ud83d\ude00\uD83D\uDE00""#,
            r#""\\ud83d""#,
            r#""\\\\ud83d \\\"ud83d""#,
            r#""\ud55c\u00e9""#,
            r#""\ud83"#,
            r"\",
            "",
        ] {
            assert_eq!(first_half(json.as_bytes()), None, "{json}");
            assert_eq!(replaced(json), json);
        }
    }

    #[test]
    fn a_text_with_only_halves_is_read_one_time() {
        for unit in [r"\ud83d", r"\ude00", r"\\ud83d", r"\ud83d\ude00", r"\", r"\u", r"\ud"] {
            let mut json = unit.repeat(1024 * 1024 / unit.len()).into_bytes();
            let started = std::time::Instant::now();
            replace_halves(&mut json);
            assert!(started.elapsed().as_secs() < 2, "{unit}");
        }
    }
}
