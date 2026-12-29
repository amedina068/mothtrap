//! The key rules for JSON text. The text can have no end, because an SDK or
//! the server cut it.

use std::borrow::Cow;
use std::collections::HashSet;

use super::fields;
use super::keys::{self, Facts, MAX_PARENT, Place, Secret};
use super::text::Edits;
use super::work::{Source, Work};
use super::{Rules, STATE};
use crate::model::FILTERED;

/// The maximum number of JSON strings in JSON strings. A deeper one becomes
/// `[Filtered]`: each level can double the backslashes of the levels in it.
const MAX_STRING_DEPTH: usize = 4;

/// The maximum number of parents that `keys` remembers.
const MAX_DEPTH: usize = 512;

/// The largest number that stays under a key such as `code` in a text. It is
/// the status of an answer, and not a code of one use.
const MAX_STATUS_DIGITS: usize = 3;

/// True for a text that starts as a JSON object, a JSON array or a JSON
/// string. An app that encodes JSON text two times makes a JSON string.
pub(super) fn is_json(text: &str) -> bool {
    let text = text.trim_start();
    if text.starts_with('"') {
        let work = Work::of(text);
        let bytes = Source::new(text, &work);
        let next = skip_space(bytes, string_end(bytes, 0));
        return bytes.get(next).is_none_or(|byte| b":,".contains(byte));
    }
    text.starts_with(['{', '[']) && !text.starts_with(FILTERED)
}

/// True for JSON text whose quotes have backslashes, for example `{\"session\":\"x\"}`. A tool that
/// writes a JSON string with no quotes around it makes such a text. `keys` cannot read it.
pub(super) fn is_escaped(text: &str) -> bool {
    text.trim_start_matches(|c: char| matches!(c, '{' | '[') || c.is_ascii_whitespace())
        .starts_with('\\')
}

/// The index after the JSON at the start of the text. Other text can come
/// after it, for example `{"id":5} password="x"`. There, a quote is not a
/// quote of JSON. The JSON can be many objects, for example one on each line.
pub(super) fn end(bytes: Source<'_>) -> usize {
    let mut depth = 0_usize;
    let mut index = 0;
    // The last byte that is not white space.
    let mut before = b' ';
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'"' => {
                index = string_end(bytes, index);
                before = byte;
                continue;
            }
            b'\'' if b":,[{".contains(&before) => {
                index = fields::quote_end(bytes, index);
                before = byte;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 1 => {
                let next = bytes.get(skip_space(bytes, index + 1));
                // `user[token]=x` and `"user[token]"` are keys.
                let is_key = matches!(bytes.get(index + 1), Some(b'"' | b'='));
                if !is_key && next.is_some_and(|byte| !b"{[,".contains(byte)) {
                    bytes.count(index);
                    return index + 1;
                }
                depth = 0;
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            before = byte;
        }
        index += 1;
    }
    bytes.count(bytes.len());
    bytes.len()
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
///
/// `depth` is the number of JSON strings around the text.
pub(super) fn keys<'a>(text: &'a str, parent: &str, body: bool, depth: usize, rules: Rules<'_>) -> Cow<'a, str> {
    // A body is JSON up to its end, also when it is not correct JSON.
    let work = Work::of(text);
    let source = Source::new(text, &work);
    let bytes = source.before(if body { text.len() } else { end(source) });
    let mut edits = Edits::new(text);
    // Each object and array around the index.
    let mut outer: Vec<Block<'_>> = Vec::new();
    let mut too_deep = 0_usize;
    let mut block = Block {
        parent: Cow::Borrowed(parent),
        in_answer: rules.in_answer,
        in_session: rules.in_session,
        start: 0,
    };
    // The last key. It is the parent of the next object or array.
    let mut last = block.parent.clone();
    let mut states = None;
    let mut index = 0;
    let mut is_oauth = None;
    while let Some(found) = bytes.find(index, bytes.len(), |byte| b"\"{}[]".contains(&byte)) {
        index = found;
        match bytes.get(index) {
            Some(b'{' | b'[') => {
                if outer.len() < MAX_DEPTH {
                    let inner = Block {
                        in_answer: keys::answers(&last).unwrap_or(block.in_answer),
                        in_session: block.in_session || keys::is_holder(&last),
                        parent: last.clone(),
                        start: index,
                    };
                    outer.push(std::mem::replace(&mut block, inner));
                } else {
                    too_deep += 1;
                }
                index += 1;
                continue;
            }
            Some(b'}' | b']') => {
                if too_deep > 0 {
                    too_deep -= 1;
                } else if let Some(outer) = outer.pop() {
                    last = outer.parent.clone();
                    block = outer;
                }
                index += 1;
                continue;
            }
            _ => {}
        }
        let end = string_end(bytes, index);
        let colon = skip_space(bytes, end);
        if bytes.is_over() {
            break;
        }
        let quoted = text.get(index..end).unwrap_or_default();
        let rules = Rules {
            in_answer: block.in_answer,
            in_session: block.in_session,
            ..rules
        };
        if bytes.get(colon) != Some(&b':') {
            if let Some(filtered) = string(quoted, &last, depth, rules.under(&last)) {
                edits.replace(index, end, &filtered);
            }
            index = end;
            continue;
        }
        let key = key_text(quoted);
        // `"a":="x"` is not JSON, and its value is `"x"`.
        let sign = usize::from(bytes.get(colon + 1) == Some(&b'='));
        let start = skip_space(bytes, colon + 1 + sign);
        let mut secret = rules.rule(&key, &block.parent);
        if secret == Secret::No
            && rules.place == Place::Data
            && keys::is_code(&key)
            && *is_oauth.get_or_insert_with(|| fields::has_oauth(text))
        {
            secret = rules.of_input().rule(&key, &block.parent);
        }
        if secret == Secret::Unclear {
            let first = bytes.get(start);
            let has_state = keys::is_code(&key)
                && states
                    .get_or_insert_with(|| objects_with_state(text, bytes))
                    .contains(&block.start);
            let facts = Facts::of(&key, &block.parent, has_state);
            let of_object = if first == Some(&b'{') {
                facts.is_secret_object()
            } else {
                None
            };
            let is_secret = of_object.unwrap_or_else(|| {
                let value = text.get(start..value_end(bytes, start)).unwrap_or_default();
                match serde_json::from_str(value) {
                    Ok(value) => facts.holds_secret(&value),
                    // A list or an object with no end.
                    Err(_) if matches!(first, Some(b'[' | b'{')) => true,
                    Err(_) => facts.is_secret_text(value.trim_matches('"')),
                }
            });
            if bytes.is_over() {
                break;
            }
            secret = if is_secret { Secret::Yes } else { Secret::No };
        }
        let is_walked = secret == Secret::NotObject && bytes.get(start) == Some(&b'{');
        if secret != Secret::No && !is_walked {
            let mut end = if sign > 0 && bytes.get(start) == Some(&b'"') {
                fields::quote_end(bytes, start)
            } else {
                value_end(bytes, start)
            };
            // `"a": "token": "x"` is not JSON. There, the value is a key. In `"a": b {"token":"x"`,
            // the value ends at the second quote of the key.
            let is_string = bytes.get(start) == Some(&b'"');
            loop {
                let colon = if is_string {
                    skip_space(bytes, end)
                } else if bytes.get(end) == Some(&b'"') {
                    skip_space(bytes, end + 1)
                } else {
                    break;
                };
                let next = skip_space(bytes, colon + 1);
                if bytes.get(colon) != Some(&b':') || bytes.get(next) != Some(&b'"') {
                    break;
                }
                end = value_end(bytes, next);
            }
            if bytes.is_over() {
                break;
            }
            let value = text.get(start..end).unwrap_or_default();
            let status = secret == Secret::Common
                && value.trim_start_matches('-').len() <= MAX_STATUS_DIGITS
                && value.contains(|c: char| c.is_ascii_digit());
            let is_scalar = !value.starts_with(['"', '{', '[']);
            let is_filtered = body || !is_scalar || !(status || value.is_empty() || fields::stays(&key, value));
            if is_filtered && !is_plain(bytes, value, end, &key, rules) {
                edits.replace(start, end, &format!("\"{FILTERED}\""));
                index = end.max(start + 1);
                continue;
            }
        }
        // A list in PHP can be an object with the keys `0`, `1` and more.
        last = if key.bytes().all(|byte| byte.is_ascii_digit()) {
            block.parent.clone()
        } else if key.len() > MAX_PARENT {
            // A copy for each bracket costs too much, and no rule needs it.
            Cow::Borrowed("")
        } else {
            key
        };
        index = colon + 1;
    }
    if bytes.is_over() {
        // The rules did not read the text after this index.
        edits.replace(index, text.len(), FILTERED);
    }
    edits.finish()
}

/// An object or an array.
struct Block<'a> {
    /// The key that has it.
    parent: Cow<'a, str>,
    /// `Rules::in_answer` for its keys.
    in_answer: bool,
    /// `Rules::in_session` for its keys.
    in_session: bool,
    start: usize,
}

/// The start of each object that has the key `state`. `keys` calls it one time for a text, because
/// `state` can come after `code`.
fn objects_with_state(text: &str, bytes: Source<'_>) -> HashSet<usize> {
    let mut objects = HashSet::new();
    let mut outer: Vec<usize> = Vec::new();
    let mut too_deep = 0_usize;
    let mut block = 0;
    let mut index = 0;
    while let Some(found) = bytes.find(index, bytes.len(), |byte| b"\"{}[]".contains(&byte)) {
        index = found + 1;
        match bytes.get(found) {
            Some(b'{' | b'[') if outer.len() < MAX_DEPTH => outer.push(std::mem::replace(&mut block, found)),
            Some(b'{' | b'[') => too_deep += 1,
            Some(b'}' | b']') if too_deep > 0 => too_deep -= 1,
            Some(b'}' | b']') => block = outer.pop().unwrap_or(block),
            _ => {
                index = string_end(bytes, found);
                let is_state = text.get(found..index).is_some_and(|key| key_text(key) == STATE);
                if is_state && bytes.get(skip_space(bytes, index)) == Some(&b':') {
                    objects.insert(block);
                }
            }
        }
    }
    objects
}

/// True for `true`, `false`, `null` and an empty value, also as a text in
/// quotes. More text after the value is not JSON, so the value is then not
/// clear. A key word of the project filters each value.
fn is_plain(bytes: Source<'_>, value: &str, end: usize, key: &str, rules: Rules<'_>) -> bool {
    let text = value.strip_prefix('"').and_then(|text| text.strip_suffix('"'));
    let is_plain = match text {
        Some(text) => fields::is_plain_text(text),
        None => !value.is_empty() && fields::is_plain(value),
    };
    is_plain
        && rules.place != Place::Hash
        && !rules.has_project_word(key)
        && bytes
            .get(skip_space(bytes, end))
            .is_none_or(|byte| b",}]".contains(byte))
}

/// Scrubs the text in a JSON string that has its own quotes. It returns the
/// new JSON string, or `None` when the text does not change.
///
/// A text can write a backslash and a quote as `\u005c` and `\u0022`. The new
/// JSON string has the short form, so many levels of JSON in JSON make it
/// much longer than the text. Thus the depth and the length have a limit.
fn string(quoted: &str, parent: &str, depth: usize, rules: Rules<'_>) -> Option<String> {
    if !quoted.contains('\\') {
        return None;
    }
    let decoded = serde_json::from_str::<String>(quoted);
    let closed = decoded.is_ok();
    let decoded = decoded.unwrap_or_else(|_| open_string(quoted.get(1..).unwrap_or_default()));
    if !decoded.contains('"') {
        return None;
    }
    if depth >= MAX_STRING_DEPTH {
        return Some(format!("\"{FILTERED}\""));
    }
    let Cow::Owned(scrubbed) = fields::fields(&decoded, parent, depth + 1, rules) else {
        return None;
    };
    let mut json = serde_json::to_string(&scrubbed).ok()?;
    if json.len() > 4 * quoted.len() + 64 {
        return Some(format!("\"{FILTERED}\""));
    }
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
fn string_end(bytes: Source<'_>, start: usize) -> usize {
    if bytes.is_over() {
        return bytes.len();
    }
    let mut index = start + 1;
    while let Some(&byte) = bytes.get(index) {
        index += match byte {
            b'\\' => 2,
            _ => 1,
        };
        if byte == b'"' {
            break;
        }
    }
    let end = index.min(bytes.len());
    bytes.count(end.saturating_sub(start));
    end
}

/// The index after the JSON value that starts at `start`. An object or an
/// array ends at its closing bracket, or at the end of the text. A scalar
/// ends before `,`, `}`, `]` or white space. A value that is not JSON ends at
/// the end of the line at the latest. The `]` of `user[token]` is a part of
/// it.
pub(super) fn value_end(bytes: Source<'_>, start: usize) -> usize {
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
                            bytes.count(index - start);
                            return index + 1;
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            bytes.count(bytes.len() - start);
            bytes.len()
        }
        Some(_) => {
            let word = scalar_end(bytes, start, true);
            let next = skip_space(bytes, word);
            let rest = bytes.get(word..next).unwrap_or_default();
            let ends = rest.contains(&b'\n') || bytes.get(next).is_none_or(|byte| b",}]\"".contains(byte));
            let word_text = bytes.get(start..word).and_then(|word| std::str::from_utf8(word).ok());
            if ends || word_text.is_some_and(|word| fields::stays("", word)) {
                word
            } else {
                // `"password": two words` is not JSON.
                scalar_end(bytes, start, false)
            }
        }
    }
}

/// The index after a value with no `"` at its start. With `word`, the value
/// ends at white space, and not only at the end of the line. A `'` or a `` ` ``
/// or a `\"` starts a string that is a part of the value, and a `"` ends the value.
fn scalar_end(bytes: Source<'_>, start: usize, word: bool) -> usize {
    let mut index = start;
    let mut open = 0_usize;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'[' => open += 1,
            b']' if open > 0 => open -= 1,
            // `a="b c"` is one value.
            b'"' if index > start
                && bytes.get(index - 1) == Some(&b'=')
                && bytes.get(index + 1).is_some_and(|byte| !b",}]".contains(byte)) =>
            {
                index = fields::quote_end(bytes, index);
                continue;
            }
            // `a"b` is one value, and `a "b"` is a value and a key.
            b'"' if index > start
                && !bytes.get(index - 1).is_some_and(u8::is_ascii_whitespace)
                && bytes.get(index + 1).is_some_and(u8::is_ascii_alphanumeric) => {}
            b',' | b'}' | b']' | b'\n' | b'\r' | b'"' => break,
            b'\'' | b'`' | b'\\' if index == start || bytes.get(index - 1) == Some(&b'=') => {
                index = fields::quote_end(bytes, index);
                continue;
            }
            _ if word && byte.is_ascii_whitespace() => break,
            _ => {}
        }
        index += 1;
    }
    let end = index.min(bytes.len());
    bytes.count(end.saturating_sub(start));
    end
}

/// The index of the first byte at or after `start` that is not white space.
fn skip_space(bytes: Source<'_>, start: usize) -> usize {
    start + bytes.run(start, |byte| byte.is_ascii_whitespace())
}
