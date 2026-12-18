//! The fix references in a commit message or a pull request. `.council/github-integration/PLAN.md`,
//! section 7.2, gives the rules:
//!
//! - A keyword, an optional `:`, then one or more references with `,` or `and` between them.
//! - The keywords, in any case: `fix`, `fixes`, `fixed`, `close`, `closes`, `closed`, `resolve`,
//!   `resolves` and `resolved`.
//! - A reference is a short id (`MOTH-48213`), or an issue URL
//!   `<APP_URL>/projects/<id>/issues/<id>` on the host of `APP_URL`.
//! - A reference with no keyword does not count, so `See MOTH-12` changes nothing.
//! - The digits of a short id end at a word boundary, so `MOTH-12abc` is not a reference.
//! - At most 20 references from one text.
//!
//! The text comes from GitHub, so it is untrusted. The parser only reads it and returns ids. The
//! caller decides which issues a commit can change.

use reqwest::Url;

use crate::models::IssueId;
use crate::services::{app_url, short_ids};

/// The most references of one commit or one pull request.
pub const MAX_REFERENCES: usize = 20;

const KEYWORDS: [&str; 9] = [
    "fix", "fixes", "fixed", "close", "closes", "closed", "resolve", "resolves", "resolved",
];

/// The issue ids of the fix references in the text, with the prefix and `APP_URL` of this
/// instance.
pub fn for_instance(text: &str) -> Vec<IssueId> {
    parse(text, &short_ids::prefix(), &app_url::root())
}

/// The issue ids of the fix references in the text, in their order, each one time.
pub fn parse(text: &str, prefix: &str, app_url: &str) -> Vec<IssueId> {
    let app = Url::parse(app_url).ok();
    let mut ids: Vec<IssueId> = Vec::new();
    let mut position = 0;

    while position < text.len() && ids.len() < MAX_REFERENCES {
        let Some((start, end)) = next_word(text, position) else {
            break;
        };
        position = end;

        if !KEYWORDS
            .iter()
            .any(|keyword| text[start..end].eq_ignore_ascii_case(keyword))
        {
            continue;
        }

        let mut cursor = after_keyword(text, end);

        while let Some((id, next)) = reference(text, cursor, prefix, app.as_ref()) {
            if !ids.contains(&id) {
                ids.push(id);
            }

            position = next;

            if ids.len() == MAX_REFERENCES {
                break;
            }

            match separator(text, next) {
                Some(after) => cursor = after,
                None => break,
            }
        }
    }

    ids
}

/// The next run of ASCII letters at or after `from` that starts and ends at a word boundary.
fn next_word(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut index = from;

    while index < bytes.len() {
        if !bytes[index].is_ascii_alphabetic() {
            index += 1;
            continue;
        }

        let start = index;

        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }

        let before = start.checked_sub(1).map(|at| bytes[at]);
        let after = bytes.get(index).copied();

        if !before.is_some_and(is_word_byte) && !after.is_some_and(is_word_byte) {
            return Some((start, index));
        }
    }

    None
}

/// The position after the spaces, the optional `:` and the spaces that follow a keyword.
fn after_keyword(text: &str, end: usize) -> usize {
    let cursor = skip_spaces(text, end);

    match text.as_bytes().get(cursor) {
        Some(b':') => skip_spaces(text, cursor + 1),
        _ => cursor,
    }
}

/// The position of the next reference after `,`, `, and` or `and`, or `None`.
fn separator(text: &str, from: usize) -> Option<usize> {
    let cursor = skip_spaces(text, from);
    let bytes = text.as_bytes();

    if bytes.get(cursor) == Some(&b',') {
        let cursor = skip_spaces(text, cursor + 1);

        return Some(and_word(text, cursor).unwrap_or(cursor));
    }

    and_word(text, cursor).filter(|after| *after > cursor)
}

/// The position after the word `and` and its spaces, when the word starts at `from`.
fn and_word(text: &str, from: usize) -> Option<usize> {
    let word = text.get(from..from + 3)?;
    let next = text.as_bytes().get(from + 3).copied();

    (word.eq_ignore_ascii_case("and") && next.is_some_and(|byte| byte == b' ' || byte == b'\t'))
        .then(|| skip_spaces(text, from + 3))
}

/// The issue id of the reference at `from`, and the position after it.
fn reference(text: &str, from: usize, prefix: &str, app: Option<&Url>) -> Option<(IssueId, usize)> {
    short_id(text, from, prefix).or_else(|| issue_url(text, from, app?))
}

/// `<prefix>-<digits>` at `from`. The digits end at a word boundary.
fn short_id(text: &str, from: usize, prefix: &str) -> Option<(IssueId, usize)> {
    let bytes = text.as_bytes();
    let head = text.get(from..from + prefix.len())?;

    if !head.eq_ignore_ascii_case(prefix) || bytes.get(from + prefix.len()) != Some(&b'-') {
        return None;
    }

    let start = from + prefix.len() + 1;
    let end = start + bytes[start..].iter().take_while(|byte| byte.is_ascii_digit()).count();

    if end == start || bytes.get(end).copied().is_some_and(is_word_byte) {
        return None;
    }

    positive(&text[start..end]).map(|id| (id, end))
}

/// An issue URL on the host of `APP_URL` at `from`: `<APP_URL>/projects/<id>/issues/<id>`, with an
/// optional `/`, query or fragment.
fn issue_url(text: &str, from: usize, app: &Url) -> Option<(IssueId, usize)> {
    let rest = &text[from..];
    let lower = rest.get(..8).unwrap_or(rest).to_ascii_lowercase();

    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return None;
    }

    let length = rest
        .find(|char: char| char.is_whitespace() || matches!(char, ',' | ')' | '>' | ']' | '"' | '\'' | '<'))
        .unwrap_or(rest.len());
    let candidate = rest[..length].trim_end_matches(['.', ';', ':', '!', '?']);
    let url = Url::parse(candidate).ok()?;

    if url.host_str() != app.host_str() || url.port_or_known_default() != app.port_or_known_default() {
        return None;
    }

    let base = app.path().trim_end_matches('/');
    let path = url.path().strip_prefix(base)?;
    let mut parts = path.trim_end_matches('/').split('/');
    let shape = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    );
    let (Some(""), Some("projects"), Some(project), Some("issues"), Some(issue), None) = shape else {
        return None;
    };

    if !is_digits(project) || !is_digits(issue) {
        return None;
    }

    positive(issue).map(|id| (id, from + candidate.len()))
}

fn positive(digits: &str) -> Option<IssueId> {
    digits.parse::<i64>().ok().filter(|id| *id > 0).map(IssueId::new)
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn skip_spaces(text: &str, from: usize) -> usize {
    from + text.as_bytes()[from.min(text.len())..]
        .iter()
        .take_while(|byte| **byte == b' ' || **byte == b'\t')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "https://errors.example.com";

    const NONE: [i64; 0] = [];

    fn ids(text: &str) -> Vec<i64> {
        parse(text, "MOTH", APP).into_iter().map(IssueId::get).collect()
    }

    #[test]
    fn a_keyword_and_a_list_of_short_ids_give_each_id() {
        assert_eq!(ids("Fixes MOTH-1, MOTH-2"), [1, 2]);
        assert_eq!(ids("closes: MOTH-3"), [3]);
        assert_eq!(ids("RESOLVED MOTH-4"), [4]);
        assert_eq!(ids("fix MOTH-5 and MOTH-6, and MOTH-7"), [5, 6, 7]);
        assert_eq!(ids("Fixed:MOTH-8."), [8]);
        assert_eq!(ids("Refund twice\n\nResolves moth-9"), [9]);
    }

    #[test]
    fn each_keyword_counts() {
        for keyword in KEYWORDS {
            assert_eq!(ids(&format!("{keyword} MOTH-10")), [10], "{keyword}");
        }
    }

    #[test]
    fn an_issue_url_on_the_host_of_app_url_gives_its_id() {
        assert_eq!(ids("Fixes https://errors.example.com/projects/3/issues/42"), [42]);
        assert_eq!(
            ids("Fixes https://errors.example.com/projects/3/issues/42/?event=abc, MOTH-1."),
            [42, 1]
        );
        assert_eq!(
            parse(
                "fixes http://localhost:8080/mothtrap/projects/1/issues/7.",
                "MOTH",
                "http://localhost:8080/mothtrap"
            ),
            [IssueId::new(7)]
        );
    }

    #[test]
    fn an_issue_url_on_another_host_gives_nothing() {
        assert_eq!(ids("Fixes https://evil.example.com/projects/3/issues/42"), NONE);
        assert_eq!(ids("Fixes https://errors.example.com:8443/projects/3/issues/42"), NONE);
        assert_eq!(
            ids("Fixes https://errors.example.com.evil.example/projects/3/issues/42"),
            NONE
        );
        assert_eq!(
            ids("Fixes https://errors.example.com/projects/3/issues/42/events"),
            NONE
        );
        assert_eq!(ids("Fixes https://errors.example.com/projects/x/issues/42"), NONE);
    }

    #[test]
    fn a_reference_with_no_keyword_gives_nothing() {
        assert_eq!(ids("See MOTH-5"), NONE);
        assert_eq!(ids("MOTH-5"), NONE);
        assert_eq!(ids("prefixes MOTH-5"), NONE);
        assert_eq!(ids("unfixed MOTH-5"), NONE);
        assert_eq!(ids("Fixes the cart. MOTH-5"), NONE);
    }

    #[test]
    fn the_digits_must_end_at_a_word_boundary() {
        assert_eq!(ids("fixes MOTH-12abc"), NONE);
        assert_eq!(ids("fixes MOTH-12_x"), NONE);
        assert_eq!(ids("fixes MOTH-"), NONE);
        assert_eq!(ids("fixes MOTH-0"), NONE);
        assert_eq!(ids("fixes MOTHS-12"), NONE);
        assert_eq!(ids("fixes SHOP-12"), NONE);
        assert_eq!(ids("fixes MOTH-12-follow-up"), [12]);
    }

    #[test]
    fn a_list_stops_at_a_word_that_is_not_a_separator() {
        assert_eq!(ids("Fixes MOTH-1 MOTH-2"), [1]);
        assert_eq!(ids("Fixes MOTH-1, see MOTH-2"), [1]);
        assert_eq!(ids("Fixes MOTH-1 and closes MOTH-2"), [1, 2]);
    }

    #[test]
    fn the_first_20_references_count() {
        let list: Vec<String> = (1..=25).map(|id| format!("MOTH-{id}")).collect();
        let text = format!("Fixes {}", list.join(", "));

        assert_eq!(ids(&text), (1..=20).collect::<Vec<i64>>());
    }

    #[test]
    fn a_repeated_reference_counts_one_time() {
        assert_eq!(ids("Fixes MOTH-1, MOTH-1. Closes MOTH-1 and MOTH-2"), [1, 2]);
    }

    #[test]
    fn the_prefix_of_the_instance_counts() {
        assert_eq!(parse("Fixes SHOP-12", "SHOP", APP), [IssueId::new(12)]);
        assert_eq!(parse("Fixes MOTH-12", "SHOP", APP), Vec::<IssueId>::new());
    }

    #[test]
    fn text_with_other_characters_does_not_break_the_parser() {
        assert_eq!(ids("Fixé ünïcode — fixes"), NONE);
        assert_eq!(ids("Ça fixes MOTH-3 ✓"), [3]);
        assert_eq!(ids(""), NONE);
        assert_eq!(ids("fixes "), NONE);
        assert_eq!(ids("fixes https://"), NONE);
    }
}
