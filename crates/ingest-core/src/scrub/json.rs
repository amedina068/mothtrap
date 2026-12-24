//! The key rules for JSON text. The text can have no end, because an SDK or
//! the server cut it.

use std::borrow::Cow;

use super::Scrubber;
use super::fields;
use super::keys::{MAX_PARENT, Secret};
use super::text::Edits;
use crate::model::FILTERED;

/// The maximum number of parents that `keys` remembers.
const MAX_DEPTH: usize = 512;

/// The largest number that stays under a key such as `code` in a text. It is
/// the status of an answer, and not a code of one use.
const MAX_STATUS_DIGITS: usize = 3;

/// True for a text that starts as a JSON object, a JSON array or a JSON
/// string. An app that encodes JSON text two times makes a JSON string.
pub(super) fn is_json(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with(['{', '[', '"']) && !text.starts_with(FILTERED)
}

/// Applies rule 3 to JSON text. Each `"key": value` with a sensitive key gets
/// `"key": "[Filtered]"`. The value can be a string, an object, an array or a
/// scalar, and it can end at the end of the text with no closing quote or
/// bracket.
///
/// `parent` is the key that has the text. An array gives its own key to its
/// items. A string that has JSON text gets the same rules.
///
/// With `body`, the text is a request body, and each value of a sensitive key
/// changes. Else `null` and the other values of `fields::stays` stay.
pub(super) fn keys<'a>(text: &'a str, parent: &str, body: bool, scrubber: &Scrubber) -> Cow<'a, str> {
    let bytes = text.as_bytes();
    let mut edits = Edits::new(text);
    // The key of each object and array around the index.
    let mut parents: Vec<Cow<'_, str>> = Vec::new();
    let mut too_deep = 0_usize;
    let mut parent = Cow::Borrowed(parent);
    // The last key. It is the parent of the next object or array.
    let mut last = parent.clone();
    let mut index = 0;
    while let Some(found) = bytes
        .get(index..)
        .and_then(|rest| rest.iter().position(|byte| b"\"{}[]".contains(byte)))
    {
        index += found;
        match bytes.get(index) {
            Some(b'{' | b'[') => {
                if parents.len() < MAX_DEPTH {
                    parents.push(std::mem::replace(&mut parent, last.clone()));
                } else {
                    too_deep += 1;
                }
                index += 1;
                continue;
            }
            Some(b'}' | b']') => {
                if too_deep > 0 {
                    too_deep -= 1;
                } else if let Some(outer) = parents.pop() {
                    last = outer.clone();
                    parent = outer;
                }
                index += 1;
                continue;
            }
            _ => {}
        }
        let end = string_end(bytes, index);
        let colon = skip_space(bytes, end);
        let quoted = text.get(index..end).unwrap_or_default();
        if bytes.get(colon) != Some(&b':') {
            if let Some(filtered) = string(quoted, &last, scrubber) {
                edits.replace(index, end, &filtered);
            }
            index = end;
            continue;
        }
        let key = key_text(quoted);
        let start = skip_space(bytes, colon + 1);
        let secret = scrubber.rule(&key, &parent);
        if secret != Secret::No {
            let end = value_end(bytes, start);
            let value = text.get(start..end).unwrap_or_default();
            let status = secret == Secret::Common
                && value.trim_start_matches('-').len() <= MAX_STATUS_DIGITS
                && value.contains(|c: char| c.is_ascii_digit());
            let is_scalar = !value.starts_with(['"', '{', '[']);
            if body || !is_scalar || !(status || value.is_empty() || fields::stays(&key, value)) {
                edits.replace(start, end, &format!("\"{FILTERED}\""));
                index = end.max(start + 1);
                continue;
            }
        }
        // A list in PHP can be an object with the keys `0`, `1` and more.
        last = if key.bytes().all(|byte| byte.is_ascii_digit()) {
            parent.clone()
        } else if key.len() > MAX_PARENT {
            // A copy for each bracket costs too much, and no rule needs it.
            Cow::Borrowed("")
        } else {
            key
        };
        index = colon + 1;
    }
    edits.finish()
}

/// Scrubs the text in a JSON string that has its own quotes. It returns the
/// new JSON string, or `None` when the text does not change.
///
/// Each level of JSON in JSON has two times the backslashes of the level
/// around it, so the number of levels is small in each text.
fn string(quoted: &str, parent: &str, scrubber: &Scrubber) -> Option<String> {
    if !quoted.contains('\\') {
        return None;
    }
    let decoded = serde_json::from_str::<String>(quoted);
    let closed = decoded.is_ok();
    let decoded = decoded.unwrap_or_else(|_| open_string(quoted.get(1..).unwrap_or_default()));
    if !decoded.contains('"') {
        return None;
    }
    let Cow::Owned(scrubbed) = fields::fields(&decoded, parent, scrubber) else {
        return None;
    };
    let mut json = serde_json::to_string(&scrubbed).ok()?;
    if !closed && !is_closed(quoted) {
        json.pop();
    }
    Some(json)
}

/// True when the last quote ends the string.
fn is_closed(quoted: &str) -> bool {
    quoted.len() > 1
        && quoted
            .strip_suffix('"')
            .is_some_and(|text| text.bytes().rev().take_while(|&byte| byte == b'\\').count() % 2 == 0)
}

/// Decodes the usual escapes of a string that is not valid, for example
/// because the text is cut. Another escape stays.
fn open_string(text: &str) -> String {
    let text = if is_closed(text) {
        text.get(..text.len() - 1).unwrap_or_default()
    } else {
        text
    };
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        decoded.push_str(rest.get(..at).unwrap_or_default());
        let escape = rest.get(at..).unwrap_or_default();
        let (length, character) = match escape.as_bytes().get(1) {
            Some(&byte @ (b'\\' | b'"' | b'/')) => (2, char::from(byte)),
            Some(b'n') => (2, '\n'),
            Some(b'r') => (2, '\r'),
            Some(b't') => (2, '\t'),
            Some(b'u') if escape.starts_with("\\u0022") => (6, '"'),
            _ => (1, '\\'),
        };
        decoded.push(character);
        rest = escape.get(length..).unwrap_or_default();
    }
    decoded.push_str(rest);
    decoded
}

/// The text of a JSON key, from the key with its quotes. A key with escapes
/// is decoded. A key that does not decode keeps its raw text.
fn key_text(quoted: &str) -> Cow<'_, str> {
    if !quoted.contains('\\') {
        return Cow::Borrowed(quoted.trim_matches('"'));
    }
    serde_json::from_str::<String>(quoted).map_or_else(|_| Cow::Borrowed(quoted.trim_matches('"')), Cow::Owned)
}

/// The index after the JSON string that starts at `start` (a `"`). A
/// string with no closing quote ends at the end of the text.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

/// The index after the JSON value that starts at `start`. An object or an
/// array ends at its closing bracket, or at the end of the text. A scalar
/// ends before `,`, `}`, `]` or white space.
fn value_end(bytes: &[u8], start: usize) -> usize {
    match bytes.get(start) {
        None => start,
        Some(b'"') => string_end(bytes, start),
        Some(b'{' | b'[') => {
            let mut depth = 0_usize;
            let mut index = start;
            while let Some(&byte) = bytes.get(index) {
                match byte {
                    b'"' => {
                        index = string_end(bytes, index);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return index + 1;
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            bytes.len()
        }
        Some(_) => {
            let mut index = start;
            while let Some(&byte) = bytes.get(index) {
                if matches!(byte, b',' | b'}' | b']') || byte.is_ascii_whitespace() {
                    break;
                }
                index += 1;
            }
            index
        }
    }
}

/// The index of the first byte at or after `start` that is not white space.
fn skip_space(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    index
}
