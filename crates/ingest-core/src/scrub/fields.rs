//! The rules for a key with a value in a text (rule 5 of
//! `docs/event-model.md`): `"password": "x"`, `password=x`, `password: x`,
//! `<password>x</password>` and `--password x`. The key rules decide which
//! value becomes `[Filtered]`.
//!
//! The scan looks for the sign between a key and its value, and then reads
//! the key before the sign and the value after it. A key ends at the sign
//! before it, and the scan goes on after a value that it filters. So each
//! rule reads a character a fixed number of times. `work` stops a hostile
//! text that finds an exception.

use std::borrow::Cow;
use std::cell::Cell;

use super::json;
use super::keys::{self, Facts, Place, Secret};
use super::text::{Edits, replace};
use super::work::{Source, Work};
use super::{Rules, is_message, logins};
use crate::model::FILTERED;

/// The maximum length of a key in quotes and of a value in parentheses.
const MAX_SHORT: usize = 256;

/// Applies the key rules to free text. JSON text also gets the rules of
/// `json::keys`, which know the parent of a key. `depth` is the number of JSON
/// strings around the text.
pub(super) fn fields<'a>(text: &'a str, parent: &str, depth: usize, rules: Rules<'_>) -> Cow<'a, str> {
    // The text for the hash of the grouping keeps its old rules.
    let is_escaped = rules.place != Place::Hash && json::is_escaped(text);
    if is_escaped || !json::is_json(text) {
        return Scan::new(text, &Work::of(text), rules).run(0);
    }
    replace(json::keys(text, parent, false, depth, rules), |text| {
        let work = Work::of(text);
        let end = json::end(Source::new(text, &work));
        Scan::new(text, &work, rules).run(end)
    })
}

/// The sign between a key and its value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    /// `:`
    Colon,
    /// `=`
    Equal,
    /// `:=`
    Assign,
    /// `=>`
    Arrow,
}

/// A quote with the backslashes before it. A quote in JSON text that is a
/// string of other JSON text has one or more of them.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Quote {
    byte: u8,
    slashes: usize,
}

impl Quote {
    fn at(bytes: Source<'_>, index: usize) -> Option<Self> {
        let slashes = bytes.run(index, |byte| byte == b'\\');
        let byte = *bytes.get(index + slashes)?;
        is_quote(byte).then_some(Self { byte, slashes })
    }

    fn len(self) -> usize {
        self.slashes + 1
    }
}

/// The key before a sign.
struct Key<'a> {
    name: Cow<'a, str>,
    quote: Option<Quote>,
    /// White space comes between the key and the sign.
    spaced: bool,
    /// The byte before a key with no quotes.
    before: Option<u8>,
    secret: Secret,
}

struct Scan<'a, 's> {
    text: &'a str,
    bytes: Source<'s>,
    /// The end of the JSON at the start of the text.
    json_end: usize,
    rules: Rules<'s>,
    /// True when the text has a parameter of an OAuth request. The scan searches
    /// it one time, when it finds `code`.
    oauth: Cell<Option<bool>>,
    /// The start and the end of the last value that `is_parameter` read, and
    /// true when `&name=` comes after it.
    next_pair: Cell<(usize, usize, bool)>,
    edits: Edits<'a>,
    /// The end of the last value that the scan filtered. No key starts
    /// before it.
    floor: usize,
    /// No `key: value` before this index has a secret value.
    clear: usize,
    /// No `)` comes between a value and this index.
    no_close: usize,
    /// No `=` comes between a `Digest` header and this index.
    no_equal: usize,
    /// Each header value that starts before this index has `[Filtered]`.
    header_clear: usize,
    /// The start and the end of the last text with no white space that `last_at` read, and the index
    /// of its last `@`.
    last_run: Cell<(usize, usize, Option<usize>)>,
}

impl<'a, 's> Scan<'a, 's> {
    fn new(text: &'a str, work: &'s Work, rules: Rules<'s>) -> Self
    where
        'a: 's,
    {
        Self {
            text,
            bytes: Source::new(text, work),
            json_end: 0,
            rules,
            oauth: Cell::new(None),
            next_pair: Cell::new((0, 0, false)),
            edits: Edits::new(text),
            floor: 0,
            clear: 0,
            no_close: 0,
            no_equal: 0,
            header_clear: 0,
            last_run: Cell::new((0, 0, None)),
        }
    }

    /// Filters the values. The text before `json_end` is JSON.
    fn run(mut self, json_end: usize) -> Cow<'a, str> {
        self.json_end = json_end;
        let mut index = 0;
        while let Some(at) = self
            .bytes
            .find(index, self.bytes.len(), |byte| byte == b':' || byte == b'=')
        {
            // After the limit, `run` returns the rest of the text, and `::` and
            // `==` jump over it. So the check comes before each jump.
            if self.bytes.is_over() {
                break;
            }
            let after = self.byte(at + 1);
            let (sign, length) = match (self.byte(at), after) {
                (Some(b':'), Some(b':')) => {
                    index = at + self.bytes.run(at, |byte| byte == b':');
                    continue;
                }
                (Some(b':'), Some(b'=')) => (Sign::Assign, 2),
                (Some(b':'), _) => (Sign::Colon, 1),
                (_, Some(b'>')) => (Sign::Arrow, 2),
                (_, Some(b'=')) => {
                    // `a == b` and `a === b` compare two values. But the value
                    // of `token==x` is `=x`.
                    let end = at + self.bytes.run(at, |byte| byte == b'=');
                    let compares = at == 0
                        || self.byte(at - 1).is_none_or(|byte| byte.is_ascii_whitespace())
                        || self.byte(end).is_none_or(|byte| byte.is_ascii_whitespace());
                    if compares {
                        index = end;
                        continue;
                    }
                    (Sign::Equal, 1)
                }
                _ => (Sign::Equal, 1),
            };
            index = at + length;
            let end = self
                .key(at, sign)
                .filter(|key| self.is_secret(key, sign, index))
                .and_then(|mut key| {
                    if key.secret == Secret::Unclear {
                        key.secret = Secret::Yes;
                    }
                    self.value(&key, sign, index)
                });
            if self.bytes.is_over() {
                break;
            }
            if let Some(end) = end {
                self.floor = end;
                index = end;
            } else if after == Some(b'=') {
                index = at + 1 + self.bytes.run(at + 1, |byte| byte == b'=');
            }
        }
        if self.bytes.is_over() {
            // The rules did not read the text after the last sign.
            self.edits.replace(index, self.bytes.len(), FILTERED);
        }
        self.edits.finish()
    }

    fn byte(&self, index: usize) -> Option<u8> {
        self.bytes.get(index).copied()
    }

    fn part(&self, start: usize, end: usize) -> &'a str {
        self.text.get(start..end).unwrap_or_default()
    }

    /// The number of bytes before `end`, and not before `floor`, that match.
    fn back(&self, end: usize, matches: impl Fn(u8) -> bool) -> usize {
        self.bytes.back(self.floor, end, matches)
    }

    /// Reads the sensitive key that ends before the sign.
    fn key(&self, sign_at: usize, sign: Sign) -> Option<Key<'a>> {
        let space = self.back(sign_at, |byte| byte.is_ascii_whitespace());
        let mut end = sign_at - space;
        if end <= self.floor {
            return None;
        }
        if self.byte(end - 1) == Some(b')') {
            if sign == Sign::Equal && self.byte(sign_at + 1) == Some(b'(') {
                return self.column(end - 1);
            }
            end -= 1;
        }
        if end > self.floor && self.byte(end - 1).is_some_and(is_quote) {
            return self.quoted_key(end, space > 0, sign);
        }
        if self.part(end, sign_at).contains(['\n', '\r']) {
            return None;
        }
        let start = end - self.back(end, is_name);
        let mut name = self.part(start, end);
        if name.is_empty() {
            return None;
        }
        let mut secret = self.rules.text_rule(name);
        // `access key: x` and `security code = x`.
        if secret != Secret::Yes
            && start > self.floor + 1
            && self.byte(start - 1) == Some(b' ')
            && ["key", "code", "number", "id"]
                .iter()
                .any(|word| name.eq_ignore_ascii_case(word))
        {
            let two = self.part(start - 1 - self.back(start - 1, is_name), end);
            if two.len() <= MAX_SHORT && self.rules.text_rule(two) == Secret::Yes {
                (name, secret) = (two, Secret::Yes);
            }
        }
        let mut name = Cow::Borrowed(name);
        if secret != Secret::Yes && name.contains("%5") {
            let decoded = name.replace("%5B", "[").replace("%5D", "]");
            let decoded = decoded.replace("%5b", "[").replace("%5d", "]");
            // Only a query and a form have these escapes.
            secret = self.rules.of_input().text_rule(&decoded);
            name = Cow::Owned(decoded);
        }
        if secret == Secret::No && self.is_parameter(&name, start, sign_at, sign) {
            secret = self.rules.of_input().text_rule(&name);
        }
        (secret != Secret::No).then(|| Key {
            name,
            quote: None,
            spaced: space > 0,
            before: start.checked_sub(1).and_then(|index| self.byte(index)),
            secret,
        })
    }

    /// Looks at the value of a key when the name does not tell enough. The value starts at or after
    /// `at`.
    fn is_secret(&self, key: &Key<'_>, sign: Sign, at: usize) -> bool {
        if self.rules.place == Place::Hash {
            return true;
        }
        let is_json = sign == Sign::Colon && key.quote.is_some_and(|quote| quote.byte == b'"' && quote.slashes == 0);
        if is_json && at <= self.json_end {
            // `json::keys` knows the parent `errors` of `"password": ["The password is too short."]`.
            let start = at + self.bytes.run(at, |byte| byte.is_ascii_whitespace());
            let value = self.part(start, json::value_end(self.bytes, start));
            if let Ok(value) = serde_json::from_str(value) {
                if is_message(&value) {
                    return false;
                }
                if key.secret == Secret::Unclear {
                    return Facts::of(&key.name, "", false).holds_secret(&value);
                }
            }
        }
        if key.secret == Secret::Unclear {
            // The start of a value tells if it is random.
            let start = at + self.bytes.run(at, |byte| byte.is_ascii_whitespace());
            let quote = Quote::at(self.bytes, start);
            let rest = self
                .bytes
                .get(start + quote.map_or(0, Quote::len)..)
                .unwrap_or_default();
            let ends = |byte: u8| match quote {
                Some(quote) => byte == quote.byte,
                None => byte.is_ascii_whitespace() || is_quote(byte),
            };
            let value: Vec<u8> = rest
                .iter()
                .take(MAX_SHORT)
                .copied()
                .take_while(|&byte| !ends(byte))
                .collect();
            let value = String::from_utf8_lossy(&value);
            let value = if quote.is_some() { &value } else { first_value(&value) };
            return Facts::of(&key.name, "", false).is_secret_text(value);
        }
        true
    }

    /// True when `code` or `key` before a sign is a parameter of a query or a
    /// form, for example in `/login?code=x`, in `code=x&state=y` and in the text
    /// of an OAuth request. In other texts, `code=card_declined` is the cause of
    /// an error.
    fn is_parameter(&self, name: &str, start: usize, sign_at: usize, sign: Sign) -> bool {
        if self.rules.place != Place::Data || !keys::is_code_or_key(name) {
            return false;
        }
        let before = self.bytes.get(..start).unwrap_or_default();
        if before.ends_with(b"?") || before.ends_with(b"&") || before.ends_with(b"#") || before.ends_with(b"&amp;") {
            return true;
        }
        if sign == Sign::Equal {
            let (start, end, is_pair) = self.next_pair.get();
            // Many keys can have the same text after them. The scan reads it one time.
            let is_pair = if (start..=end).contains(&(sign_at + 1)) {
                is_pair
            } else {
                let start = sign_at + 1;
                let stop = |byte: u8| b"&,;<>".contains(&byte) || byte.is_ascii_whitespace() || is_quote(byte);
                let end = start + self.bytes.run(start, |byte| !stop(byte));
                let next = end + 1 + self.bytes.run(end + 1, is_name);
                let is_pair = self.byte(end) == Some(b'&') && self.byte(next) == Some(b'=');
                self.next_pair.set((start, end, is_pair));
                is_pair
            };
            if is_pair {
                return true;
            }
        }
        keys::is_code(name) && self.is_oauth()
    }

    fn is_oauth(&self) -> bool {
        let known = self.oauth.get();
        known.unwrap_or_else(|| {
            let is_oauth = has_oauth(self.text);
            self.oauth.set(Some(is_oauth));
            is_oauth
        })
    }

    /// Reads a key in quotes. `end` is the index after its last quote.
    fn quoted_key(&self, end: usize, spaced: bool, sign: Sign) -> Option<Key<'a>> {
        let byte = self.byte(end - 1)?;
        let slashes = self.back(end - 1, |byte| byte == b'\\');
        let name_end = end - 1 - slashes;
        let from = self.floor.max(name_end.saturating_sub(MAX_SHORT));
        let length = self.bytes.back(from, name_end, |byte| {
            !is_quote(byte) && !matches!(byte, b'\\' | b'\n' | b'\r')
        });
        let start = name_end - length;
        let opens = length > 0
            && start > self.floor
            && self.byte(start - 1) == Some(byte)
            && self.back(start - 1, |byte| byte == b'\\') == slashes;
        if !opens {
            return None;
        }
        let name = self.part(start, name_end);
        // `json::keys` knows the parent of a key such as `code`, and the fields
        // of `session`. It reads only the keys in `"` before a colon.
        let is_json = end <= self.json_end && byte == b'"' && sign == Sign::Colon;
        if is_json && matches!(self.rules.rule(name, ""), Secret::Common | Secret::NotObject) {
            return None;
        }
        let mut secret = self.rules.text_rule(name);
        if secret == Secret::No && !is_json && self.rules.place == Place::Data && keys::is_code(name) && self.is_oauth()
        {
            secret = self.rules.of_input().text_rule(name);
        }
        if secret == Secret::No {
            return None;
        }
        Some(Key {
            name: Cow::Borrowed(name),
            quote: Some(Quote { byte, slashes }),
            spaced,
            before: None,
            secret,
        })
    }

    /// Reads the columns of a database error: `Key (user_id, token)=(5, x)`.
    /// The key is sensitive when one of the columns is sensitive.
    fn column(&self, end: usize) -> Option<Key<'a>> {
        let from = self.floor.max(end.saturating_sub(MAX_SHORT));
        let length = self.bytes.back(from, end, |byte| byte != b'(' && byte != b')');
        if self.byte((end - length).checked_sub(1)?) != Some(b'(') {
            return None;
        }
        let name = self
            .part(end - length, end)
            .split(',')
            .map(|name| name.trim().trim_matches('"'))
            .find(|name| self.rules.text_rule(name) == Secret::Yes)?;
        Some(Key {
            name: Cow::Borrowed(name),
            quote: None,
            spaced: false,
            before: None,
            secret: Secret::Yes,
        })
    }

    /// Filters the value that starts at or after `at`. It returns the end of
    /// the value, or `None` when the value stays.
    fn value(&mut self, key: &Key<'_>, sign: Sign, at: usize) -> Option<usize> {
        // `token=="x"`
        let twice = self.byte(at) == Some(b'=') && Quote::at(self.bytes, at + 1).is_some();
        let at = at + usize::from(sign == Sign::Equal && twice);
        let line = self.bytes.run(at, |byte| byte == b' ' || byte == b'\t');
        let prose = key.quote.is_none() && matches!(sign, Sign::Colon | Sign::Arrow);
        let space = if prose {
            line
        } else {
            self.bytes.run(at, |byte| byte.is_ascii_whitespace())
        };
        if let Some(quote) = Quote::at(self.bytes, at + space) {
            // `code: 'E1'` is prose, and `code = 'x'` is not.
            let common = sign == Sign::Equal || (sign == Sign::Colon && key.quote.is_some());
            if (key.secret == Secret::Common && !common) || (prose && self.is_parser_error(key, at)) {
                return None;
            }
            let start = at + space + quote.len();
            if key.quote.is_none() && self.closes(at + space, quote) {
                return None;
            }
            let end = value_end(self.bytes, start, quote);
            if self.is_plain(start, end, quote) {
                return None;
            }
            return Some(self.filter(start, end, None));
        }
        match sign {
            Sign::Colon | Sign::Arrow => {
                if key.secret == Secret::Common {
                    return None;
                }
                match key.quote {
                    Some(quote) => self.json_value(key, quote, at + space),
                    None if sign == Sign::Colon => self.prose(key, at + space),
                    // `print_r` of PHP: `[password] => hunter@db.test`.
                    None if self.is_new() && keys::is_password(&key.name) => {
                        let at = at + space;
                        let end = self.login_end(key, at, self.bare_end(at, false))?;
                        Some(self.filter(at, end, None))
                    }
                    None => None,
                }
            }
            Sign::Equal | Sign::Assign => {
                // In `password= user=ana`, the password is empty.
                let empty = sign == Sign::Equal && !key.spaced && line > 0;
                let common = sign == Sign::Equal && !key.spaced;
                if empty || line < space || (key.secret == Secret::Common && !common) {
                    return None;
                }
                self.assigned(key, at + line)
            }
        }
    }

    /// True for an empty text and for `true`, `false` or `null` in quotes. When
    /// more text touches the last quote, the value is not clear: `''x''`.
    fn is_plain(&self, start: usize, end: usize, quote: Quote) -> bool {
        // In SQL, `''` starts a text or is an empty text. `value_end` reads it as
        // a quote in a text.
        let two = quote.byte == b'\'' && quote.slashes == 0 && self.byte(start) == Some(b'\'');
        let end = if two { start } else { end };
        if self.rules.place == Place::Hash || !is_plain_text(self.part(start, end)) || end >= self.bytes.len() {
            return false;
        }
        let after = end + quote.len();
        let space = self.bytes.run(after, |byte| byte.is_ascii_whitespace());
        match self.byte(after + space) {
            None => true,
            Some(byte) if b",;)]}&<>".contains(&byte) => true,
            Some(byte) => space > 0 && !is_quote(byte) && !b"\\+.|".contains(&byte),
        }
    }

    /// True when the quote after a sign ends the text around the key, so the
    /// value is empty: `url="https://a.test/?token=" password="x"`. If the scan
    /// reads it as the start of a value, the value goes to the start of the
    /// next one, and the next secret stays.
    fn closes(&self, at: usize, quote: Quote) -> bool {
        let start = at + quote.len();
        let ends = |byte: Option<u8>| {
            byte.is_none_or(|byte| byte.is_ascii_whitespace() || b",;:.&()[]{}<>/?|+\"'`".contains(&byte))
        };
        if !ends(self.byte(start)) {
            return false;
        }
        let end = next_quote(self.bytes, start, quote);
        if end == start && end < self.bytes.len() {
            // `password=""` has an empty value.
            return false;
        }
        let is_inside = self.is_inside(at, quote);
        if end >= self.bytes.len() {
            return is_inside;
        }
        if self.bytes.run(end, |byte| byte == b'\\') != quote.slashes {
            // This quote ends the text around both quotes.
            return is_inside && !self.part(start, end).contains(char::is_alphanumeric);
        }
        // The next quote starts a text when a sign or a space is before it.
        let opens = self
            .byte(end - 1)
            .is_some_and(|byte| byte.is_ascii_whitespace() || b"=:({[,".contains(&byte));
        let after = self.byte(end + quote.len());
        if is_inside {
            opens || after.is_some_and(|byte| byte.is_ascii_alphanumeric())
        } else {
            opens && after.is_some_and(|byte| !byte.is_ascii_whitespace() && !b",;)]}".contains(&byte))
        }
    }

    /// True when the last quote of the same form before `at` starts a text.
    fn is_inside(&self, at: usize, quote: Quote) -> bool {
        let mut end = at;
        while let Some(index) = self.bytes.find_back(self.floor, end, |byte| byte == quote.byte) {
            let slashes = self.back(index, |byte| byte == b'\\');
            let start = index - slashes;
            if slashes == quote.slashes {
                // The quote at `floor` ends the value that the scan filtered.
                let is_end = self.floor > 0 && start == self.floor;
                return !is_end
                    && start
                        .checked_sub(1)
                        .and_then(|before| self.byte(before))
                        .is_none_or(|byte| byte.is_ascii_whitespace() || b"=:({[,<>".contains(&byte));
            }
            end = start;
        }
        false
    }

    /// `Unexpected token: '}'` tells about the text that a parser reads.
    fn is_parser_error(&self, key: &Key<'_>, at: usize) -> bool {
        let start = at.saturating_sub("unexpected token:".len());
        key.name.eq_ignore_ascii_case("token")
            && self
                .bytes
                .get(start..at)
                .is_some_and(|before| before.to_ascii_lowercase().ends_with(b"expected token:"))
    }

    /// The value after a key in quotes and `:`. A word with no quotes, such as
    /// `null` or `active`, tells nothing about a secret.
    fn json_value(&mut self, key: &Key<'_>, quote: Quote, at: usize) -> Option<usize> {
        if self.is_block(at) {
            let end = block_end(self.bytes, at);
            if self.rules.place != Place::Hash && is_plain(self.part(at, end)) {
                return None;
            }
            return Some(self.filter(at, end, Some(quote)));
        }
        let end = at
            + self.bytes.run(at, |byte| {
                !byte.is_ascii_whitespace() && !is_quote(byte) && !b",}]\\".contains(&byte)
            });
        let value = self.part(at, end);
        let secret = value.contains(|c: char| c.is_ascii_digit()) && !stays(&key.name, value);
        secret.then(|| self.filter(at, end, Some(quote)))
    }

    /// The value after `=`.
    fn assigned(&mut self, key: &Key<'_>, at: usize) -> Option<usize> {
        if self.byte(at) == Some(b'(') {
            let last = at + 1 + MAX_SHORT * 4;
            let from = self.no_close.clamp(at + 1, last);
            let end = self.bytes.find(from, last, |byte| byte == b')');
            if end.is_none() {
                self.no_close = last;
            }
            if let Some(end) = end.filter(|&end| end > at + 1) {
                if let Some(end) = self.cut_end(key, end) {
                    return Some(self.filter(at, end, None));
                }
                return (self.part(at + 1, end) != FILTERED).then(|| self.filter(at + 1, end, None));
            }
        }
        let end = if self.is_block(at) && key.secret == Secret::Yes {
            block_end(self.bytes, at)
        } else {
            let parameter = key.before.is_some_and(|byte| b"?&;".contains(&byte));
            let end = self.bare_end(at, parameter);
            // `authorization=Basic x`
            let next = end + self.bytes.run(end, |byte| byte == b' ');
            if next > end && is_scheme(self.part(at, end)) {
                let last = self.bare_end(next, parameter);
                if self.is_token(next, last) { last } else { end }
            } else {
                end
            }
        };
        let value = self.part(at, end);
        let is_done = value.strip_prefix(FILTERED).is_some_and(|rest| rest.starts_with('@'))
            && self.rules.place != Place::Hash
            && self.is_host(at + FILTERED.len() + 1);
        if is_done {
            // `password=[Filtered]@db.test`
            return Some(at + FILTERED.len());
        }
        let is_word = value != FILTERED && value.bytes().all(|byte| byte.is_ascii_alphabetic());
        let has_none = if value.is_empty() {
            // `password=&user=ana@example.com`
            matches!(self.byte(at), None | Some(b'&'))
        } else {
            is_word && stays(&key.name, value)
        };
        if !has_none && let Some(end) = self.cut_end(key, end) {
            return Some(self.filter(at, end, None));
        }
        if value == FILTERED {
            return Some(end);
        }
        if end == at || stays(&key.name, value) {
            return None;
        }
        Some(self.filter(at, end, None))
    }

    /// The value after a key with no quotes and `:`. The text is often prose,
    /// for example `password: Required`. So the key must end with a strong
    /// word, and the value must have 6 or more characters with a letter and a
    /// digit. A token must have 16, because a parser writes
    /// `unexpected token: name1`.
    fn prose(&mut self, key: &Key<'_>, at: usize) -> Option<usize> {
        if self.is_block(at) {
            // `session: { id: 5 }` tells about a session, and
            // `token: { value: "x" }` has a value.
            let open = at + 1 + self.bytes.run(at + 1, |byte| byte.is_ascii_whitespace()).min(64);
            let name = self
                .bytes
                .run(open, |byte| byte.is_ascii_alphanumeric() || b"_$-".contains(&byte));
            let colon = open + name;
            let has_name = (1..=64).contains(&name) && self.byte(colon) == Some(b':');
            let value = colon + 1 + usize::from(self.byte(colon + 1) == Some(b' '));
            let is_text = Quote::at(self.bytes, open).is_some() || (has_name && Quote::at(self.bytes, value).is_some());
            return is_text.then(|| self.filter(at, block_end(self.bytes, at), None));
        }
        if let Some((start, end)) = self.header(&key.name, at) {
            let end = self.cut_end(key, end).unwrap_or(end);
            return Some(self.filter(start, end, None));
        }
        // The port of a host has no space before it: `http://my-secret:8200/v1`. With a space, the path is
        // the name of a setting: `/prod/db/password: x`.
        let has_space = self.is_new() && self.byte(at - 1).is_some_and(|byte| byte.is_ascii_whitespace());
        let host = matches!(key.before, Some(b'/' | b'@')) && !has_space;
        if host || at < self.clear {
            return None;
        }
        let is_strong = self.rules.is_strong(&key.name);
        let has_login = || self.is_new() && keys::is_password(&key.name) && self.last_at(at).is_some();
        if !(is_strong || has_login()) {
            return None;
        }
        let end = self.bare_end(at, false);
        if let Some(end) = self.login_end(key, at, end) {
            return Some(self.filter(at, end, None));
        }
        if !is_strong {
            return None;
        }
        let value = self.part(at, end);
        let shortest = if key.name.to_ascii_lowercase().ends_with("token") {
            16
        } else {
            6
        };
        let secret = value.len() >= shortest
            && value.contains(|c: char| c.is_ascii_digit())
            && value.contains(|c: char| c.is_ascii_alphabetic());
        if !secret && value.len() >= 16 {
            // No end of this value has a digit and a letter.
            self.clear = end;
        }
        // A value with `[Filtered]` has no other secret, for example
        // `token: password=[Filtered]`.
        if let Some(filtered) = value.rfind(FILTERED) {
            self.clear = self.clear.max(at + filtered + 1);
            return None;
        }
        (secret && !stays(&key.name, value)).then(|| self.filter(at, end, None))
    }

    fn is_new(&self) -> bool {
        self.rules.place != Place::Hash
    }

    /// The end of the value of a login after `:` or `=>`: `passwd: hunter@db.test`. The value that
    /// goes to `end` can be a part of it.
    fn login_end(&self, key: &Key<'_>, at: usize, end: usize) -> Option<usize> {
        let value = self.part(at, end);
        let is_word = value.bytes().all(|byte| byte.is_ascii_alphabetic()) && stays(&key.name, value);
        if !self.is_new() || is_word && value != FILTERED {
            return None;
        }
        self.cut_end(key, end).or_else(|| {
            let last = self
                .last_at(at)
                .filter(|&last| last < end && !value.contains(FILTERED))?;
            let is_random = value.contains(|c: char| c.is_ascii_digit());
            Some(if self.is_host(last + 1) && !is_random {
                last
            } else {
                end
            })
        })
    }

    /// The end of a password that has more text after `end`: `passwd: a,b=c@db.test`. A password can
    /// have a `,` or an `&`, so it goes to the last `@` before white space. The host stays. If no host
    /// comes after the `@`, the `@` is a part of the password.
    fn cut_end(&self, key: &Key<'_>, end: usize) -> Option<usize> {
        // A token has no `&`, and the next parameter can have an `@`: `token=x&email=ana@b.test`.
        let is_parameter = self.byte(end) == Some(b'&') && !keys::is_password(&key.name);
        if !self.is_new() || key.secret != Secret::Yes || is_parameter {
            return None;
        }
        let last = self.last_at(end)?;
        Some(if self.is_host(last + 1) {
            last
        } else {
            self.bare_end(last + 1, false)
        })
    }

    /// The index of the last `@` in the text at the index that has no white space.
    fn last_at(&self, at: usize) -> Option<usize> {
        let (start, end, last) = self.last_run.get();
        if (start..end).contains(&at) {
            return last.filter(|&last| last >= at);
        }
        let mut last = None;
        let mut index = at;
        while let Some(byte) = self.byte(index) {
            let next = self.byte(index + 1);
            match byte {
                _ if byte.is_ascii_whitespace() => break,
                // The end of a tag: `<a>password=abc</a><b>ana@b.test</b>`.
                b'<' if next == Some(b'/') => break,
                // The end of a string: `"password=abc","ana@b.test"`.
                b'"' | b'\'' | b'`' if !self.has_more(index) => break,
                b'@' => last = Some(index),
                _ => {}
            }
            index += 1;
        }
        self.bytes.count(index - at);
        self.last_run.set((at, index, last));
        last
    }

    /// True for the name or the number of a host. A capital is a part of a password: `@jUh.RMs`.
    fn is_host(&self, at: usize) -> bool {
        /// The longest name of a host.
        const LONGEST: usize = 253;
        let is_name = |byte: &&u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-".contains(byte);
        let rest = self.bytes.get(at..).unwrap_or_default();
        let length = rest.iter().take(LONGEST).take_while(is_name).count();
        let after = self.byte(at + length);
        // `@db.test|x` is a part of a password.
        after.is_none_or(|byte| byte.is_ascii_whitespace() || is_quote(byte) || b":/?#&,;)]}>\\".contains(&byte))
            && logins::is_host(self.part(at, at + length).trim_end_matches('.'))
    }

    /// The secret of a header with a login, a cookie or a key. A value with no
    /// digit and fewer than 16 characters is prose, for example
    /// `Authorization: missing`.
    fn header(&mut self, name: &str, at: usize) -> Option<(usize, usize)> {
        let name = name.to_ascii_lowercase();
        let is_cookie = name.ends_with("cookie") || name.ends_with("cookies");
        let is_key = name.ends_with("x-api-key") || name.ends_with("x_api_key");
        // The names come first, so that the scan does not read a value in vain.
        if !is_cookie && !is_key && !name.ends_with("authorization") {
            return None;
        }
        if at < self.header_clear {
            return None;
        }
        let bytes = self.bytes;
        let word_end = |at: usize| {
            at + bytes.run(at, |byte| {
                !byte.is_ascii_whitespace() && !is_quote(byte) && !b",;".contains(&byte)
            })
        };
        let end = word_end(at);
        if let Some(filtered) = self.part(at, end).rfind(FILTERED) {
            self.header_clear = at + filtered + 1;
            return None;
        }
        if is_cookie {
            let mut last = end;
            while self.byte(last) == Some(b';') {
                let pair = last + 1 + self.bytes.run(last + 1, |byte| byte == b' ');
                let end = word_end(pair);
                if !self.part(pair, end).contains('=') {
                    break;
                }
                last = end;
            }
            let has_pair = last > end || self.part(at, end).contains('=');
            return (has_pair || self.is_token(at, last)).then_some((at, last));
        }
        if is_key {
            return self.is_token(at, end).then_some((at, end));
        }
        let scheme = self.part(at, end);
        let next = end + self.bytes.run(end, |byte| byte == b' ' || byte == b'\t');
        if is_scheme(scheme) {
            let end = word_end(next);
            return self.is_token(next, end).then_some((next, end));
        }
        match scheme.to_ascii_lowercase().as_str() {
            "digest" | "hawk" | "oauth" | "signature" | "aws4-hmac-sha256" => {
                // The first parameter comes soon, so the scan reads the full
                // line only when it filters the line.
                let last = next + MAX_SHORT * 4;
                let from = self.no_equal.clamp(next, last);
                let end = |byte| matches!(byte, b'\n' | b'\r');
                let Some(sign) = bytes.find(from, last, |byte| byte == b'=' || end(byte)) else {
                    self.no_equal = last;
                    return None;
                };
                (self.byte(sign) == Some(b'=')).then(|| (next, next + bytes.run(next, |byte| !end(byte))))
            }
            _ => self.is_token(at, end).then_some((at, end)),
        }
    }

    /// True for a value of a header that is not a word.
    fn is_token(&self, start: usize, end: usize) -> bool {
        let value = self.part(start, end);
        !value.contains(FILTERED) && (value.len() >= 16 || value.contains(|c: char| c.is_ascii_digit()))
    }

    /// The end of a value with no quotes. A mark such as `,` or `)` is a part
    /// of the value only before more text, and `&`, `,` or `;` is not a part
    /// of it before the next `key=`.
    fn bare_end(&self, start: usize, parameter: bool) -> usize {
        let mut index = start;
        while let Some(byte) = self.byte(index) {
            if byte == b'[' && self.is_filtered(index) {
                index += FILTERED.len();
                continue;
            }
            let more = self.has_more(index);
            match byte {
                b'<' | b'>' => break,
                b'&' if parameter => break,
                b'&' | b',' | b';' if !more || self.is_next_key(index + 1) => break,
                b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'"' | b'\'' | b'`' if !more => break,
                b'\\' => {
                    let next = index + self.bytes.run(index, |byte| byte == b'\\');
                    let ends = |byte: u8| byte.is_ascii_whitespace() || is_quote(byte);
                    if self.byte(next).is_none_or(ends) {
                        break;
                    }
                    index = next;
                }
                _ if byte.is_ascii_whitespace() => break,
                _ => index += 1,
            }
        }
        self.bytes.count(index - start);
        index
    }

    /// True when a value can go on after the mark at this index.
    fn has_more(&self, index: usize) -> bool {
        self.byte(index + 1)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || !byte.is_ascii() || b"!$#@%^*_+-/~".contains(&byte))
    }

    /// True when a key and `=` start at this index.
    fn is_next_key(&self, index: usize) -> bool {
        let rest = self.bytes.get(index..).unwrap_or_default();
        let name = rest.iter().take(65).take_while(|&&byte| is_name(byte)).count();
        (1..=64).contains(&name) && rest.get(name) == Some(&b'=')
    }

    /// True for the start of an object or of a list, and not of `[Filtered]`.
    fn is_block(&self, at: usize) -> bool {
        matches!(self.byte(at), Some(b'{' | b'[')) && !self.is_filtered(at)
    }

    fn is_filtered(&self, at: usize) -> bool {
        let rest = self.bytes.get(at..).unwrap_or_default();
        rest.starts_with(FILTERED.as_bytes())
    }

    /// The end of the value, or of a secret that starts in it and ends after
    /// it. In `password=\"secret="x"`, the first value has no end, and the
    /// quote that ends it starts the next secret.
    fn last_end(&self, start: usize, mut end: usize) -> usize {
        let mut index = start;
        while index <= end {
            let Some(at) = self.bytes.find(index, end + 2, |byte| byte == b':' || byte == b'=') else {
                break;
            };
            // A sign after the value is a part of it only in `user[token]=x`
            // and in `"token": "x"`.
            let mark = self.byte(end);
            if at > end + 1 || (at == end + 1 && !mark.is_some_and(|byte| byte == b']' || is_quote(byte))) {
                break;
            }
            let (sign, length) = match (self.byte(at), self.byte(at + 1)) {
                (Some(b'='), Some(b'>')) => (Sign::Arrow, 2),
                (Some(b'='), _) => (Sign::Equal, 1),
                _ => (Sign::Colon, 1),
            };
            index = at + length;
            let value = index + self.bytes.run(index, |byte| byte == b' ');
            if value > end + 3 {
                break;
            }
            let quote = Quote::at(self.bytes, value);
            if (quote.is_none() && at < end) || self.key(at, sign).is_none_or(|key| key.secret != Secret::Yes) {
                continue;
            }
            let Some(quote) = quote else {
                if sign == Sign::Equal {
                    end = end.max(self.bare_end(index, false));
                }
                continue;
            };
            if self.closes(value, quote) {
                continue;
            }
            let mut last = string_end(self.bytes, value + quote.len(), quote);
            if last == self.bytes.len() && value < end {
                last = next_quote(self.bytes, value + quote.len(), quote);
                if last == self.bytes.len() {
                    // Not the start of a string, for example `'` in `don't`.
                    continue;
                }
            }
            end = end.max(last);
        }
        end
    }

    /// Puts `[Filtered]` in place of the value. `quote` goes around it, so
    /// that JSON text stays JSON text.
    fn filter(&mut self, start: usize, end: usize, quote: Option<Quote>) -> usize {
        let end = self.last_end(start, end);
        if self.bytes.is_over() {
            // `run` filters the rest of the text.
            return end;
        }
        match quote {
            Some(quote) => {
                let mark = "\\".repeat(quote.slashes) + &char::from(quote.byte).to_string();
                self.edits.replace(start, end, &format!("{mark}{FILTERED}{mark}"));
            }
            None if self.part(start, end) != FILTERED => self.edits.replace(start, end, FILTERED),
            None => {}
        }
        end
    }
}

/// The value before the next `key=` and before the marks of a sentence: `bcrypt` in
/// `password_type=bcrypt,user=ana`.
fn first_value(text: &str) -> &str {
    let ends = |&(at, mark): &(usize, char)| {
        let rest = text.get(at + 1..).unwrap_or_default();
        let name = rest.bytes().take_while(|&byte| is_name(byte)).count();
        mark == '&' || (matches!(mark, ',' | ';') && name > 0 && rest.as_bytes().get(name) == Some(&b'='))
    };
    let end = text.char_indices().find(ends).map_or(text.len(), |(at, _)| at);
    let value = text.get(..end).unwrap_or_default();
    value.trim_end_matches([',', ';', '.', ')', ']', '}'])
}

fn is_quote(byte: u8) -> bool {
    matches!(byte, b'"' | b'\'' | b'`')
}

/// True for the word before the one token of an `Authorization` header.
fn is_scheme(word: &str) -> bool {
    ["basic", "bearer", "token", "apikey", "negotiate", "ntlm"]
        .iter()
        .any(|scheme| word.eq_ignore_ascii_case(scheme))
}

/// A byte of a key with no quotes. A letter that is not ASCII is also a part
/// of a key.
fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || !byte.is_ascii() || b"_.-$%~[]".contains(&byte)
}

/// True for a value that is never a secret: an empty text, an empty list or
/// object, and `true`, `false` or `null`.
pub(super) fn is_plain(value: &str) -> bool {
    is_plain_text(value)
        || [('{', '}'), ('[', ']')].iter().any(|&(open, close)| {
            value
                .strip_prefix(open)
                .and_then(|rest| rest.strip_suffix(close))
                .is_some_and(|rest| rest.trim().is_empty())
        })
}

/// True for an empty text and for the text `true`, `false` or `null`. A tag,
/// a query and a form have only texts.
pub(super) fn is_plain_text(text: &str) -> bool {
    text.is_empty()
        || ["true", "false", "null"]
            .iter()
            .any(|word| text.eq_ignore_ascii_case(word))
}

/// True for a text with a parameter of an OAuth request. There, `code` is a
/// credential.
pub(super) fn has_oauth(text: &str) -> bool {
    OAUTH_NAMES.iter().any(|name| text.contains(name))
}

/// The parameters that come with the `code` of an OAuth request.
pub(super) const OAUTH_NAMES: [&str; 3] = ["grant_type", "redirect_uri", "code_verifier"];

/// True for a value with no quotes that tells nothing: an empty value, a
/// placeholder of a query or of a template, and a number of tokens.
pub(super) fn stays(key: &str, value: &str) -> bool {
    let word = value.strip_suffix('.').unwrap_or(value);
    let is_word = |text: &str| {
        text.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
    };
    // The name of a parameter in SQL, and not a password such as `:s3cretPass`.
    let is_name = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_');
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let empty = ["none", "null", "nil", "undefined", "true", "false", "?"];
    if value == FILTERED || empty.iter().any(|empty| word.eq_ignore_ascii_case(empty)) {
        return true;
    }
    if let Some(name) = value.strip_prefix(':') {
        return is_name(name);
    }
    if let Some(name) = value.strip_prefix('%') {
        return name.len() == 1 && is_word(name);
    }
    if let Some(name) = value.strip_prefix('{').and_then(|name| name.strip_suffix('}')) {
        return digits(name) && name.len() < 3
            || !name.is_empty() && is_word(name) && !name.contains(|c: char| c.is_ascii_digit());
    }
    if let Some(number) = value.strip_prefix('$') {
        return digits(number) && number.len() < 3;
    }
    let key = key.to_ascii_lowercase();
    (key.ends_with("tokens") || key.ends_with("counts")) && digits(value)
}

/// The index of the quote that ends the string. The quote has the same
/// number of backslashes as the quote at the start, and a quote in the
/// string has more. A quote with fewer ends the string around this one. A
/// string with no end goes to the end of the text.
fn string_end(bytes: Source<'_>, start: usize, quote: Quote) -> usize {
    find_quote(bytes, start, quote, false)
}

/// The index of the quote that ends the string. `''` ends it too: it is
/// often the end of one string and the start of the next one.
fn next_quote(bytes: Source<'_>, start: usize, quote: Quote) -> usize {
    find_quote(bytes, start, quote, true)
}

/// Finds the end for `string_end`, and for `next_quote` with `two_end`.
fn find_quote(bytes: Source<'_>, start: usize, quote: Quote, two_end: bool) -> usize {
    if bytes.is_over() {
        return bytes.len();
    }
    let mut index = start;
    let mut end = bytes.len();
    while index < bytes.len() {
        let slashes = bytes.run(index, |byte| byte == b'\\');
        let at = index + slashes;
        if bytes.get(at) == Some(&quote.byte) {
            // SQL writes a quote in a string two times.
            let two = quote.byte == b'\'' && quote.slashes == 0 && bytes.get(at + 1) == Some(&b'\'');
            if two && slashes == 0 && !two_end {
                index = at + 2;
                continue;
            }
            if slashes % (2 * quote.len()) < quote.len() {
                end = at - quote.slashes.min(slashes);
                break;
            }
        }
        index = at + 1;
    }
    bytes.count(end.saturating_sub(start));
    end
}

/// The end of a secret in quotes. In `'it's x'`, a letter comes after the
/// second quote, so that quote does not end the secret. The search for the
/// next quote ends at `''`, because `password='a'b` can be there again and
/// again.
fn value_end(bytes: Source<'_>, start: usize, quote: Quote) -> usize {
    let mut end = string_end(bytes, start, quote);
    while bytes.get(end + quote.len()).is_some_and(u8::is_ascii_alphanumeric)
        && bytes.run(end, |byte| byte == b'\\') == quote.slashes
    {
        let next = next_quote(bytes, end + quote.len(), quote);
        let two = quote.byte == b'\'' && quote.slashes == 0 && bytes.get(next + 1) == Some(&b'\'');
        if two || next >= bytes.len() {
            break;
        }
        end = next;
    }
    end
}

/// The index after the string that starts at `start` with a quote, or with a
/// quote and the backslashes before it.
pub(super) fn quote_end(bytes: Source<'_>, start: usize) -> usize {
    let Some(quote) = Quote::at(bytes, start) else {
        return start + 1;
    };
    let first = start + quote.len();
    let mut end = value_end(bytes, first, quote);
    if matches!(bytes.get(first), Some(b'{' | b'[')) {
        // `\"{"a":"x"}\"`: the quotes in the value have no backslash.
        end = end.max(block_end(bytes, first));
    }
    bytes.len().min(end + quote.len())
}

/// The index after the object or the list that starts at `start`. A block
/// with no end goes to the end of the text.
fn block_end(bytes: Source<'_>, start: usize) -> usize {
    let mut depth = 0_usize;
    let mut index = start;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    bytes.count(index - start);
                    return index + 1;
                }
            }
            b'\\' | b'"' | b'\'' | b'`' => {
                let Some(quote) = Quote::at(bytes, index) else {
                    index += bytes.run(index, |byte| byte == b'\\');
                    continue;
                };
                let end = string_end(bytes, index + quote.len(), quote);
                index = end + quote.len();
                continue;
            }
            _ => {}
        }
        index += 1;
    }
    bytes.count(bytes.len() - start.min(bytes.len()));
    bytes.len()
}

/// Filters the text of an XML element with a strong name:
/// `<password>x</password>`.
pub(super) fn tags<'a>(text: &'a str, rules: Rules<'_>) -> Cow<'a, str> {
    let work = Work::of(text);
    let bytes = Source::new(text, &work);
    let mut edits = Edits::new(text);
    let mut index = 0;
    while let Some(found) = bytes.find(index, bytes.len(), |byte| byte == b'<') {
        let start = found + 1;
        let name_end = start + bytes.run(start, |byte| is_name(byte) || byte == b':');
        let tag = bytes.run(name_end, |byte| byte != b'<' && byte != b'>');
        let value = name_end + tag + 1;
        if bytes.is_over() {
            break;
        }
        if name_end == start || bytes.get(name_end + tag) != Some(&b'>') {
            index = name_end + tag;
            continue;
        }
        let end = value + bytes.run(value, |byte| byte != b'<');
        if bytes.is_over() {
            break;
        }
        index = end;
        let name = text.get(start..name_end).unwrap_or_default();
        let closes = text
            .get(end..)
            .and_then(|rest| rest.strip_prefix("</")?.strip_prefix(name))
            .is_some_and(|rest| rest.starts_with('>') || rest.starts_with(char::is_whitespace));
        let value_text = text.get(value..end).unwrap_or_default();
        let is_new = !value_text.is_empty() && value_text != FILTERED;
        if closes && is_new && rules.has_strong(name) && rules.is_secret_pair(name, value_text) {
            edits.replace(value, end, FILTERED);
        }
    }
    if bytes.is_over() {
        // The rule did not read the text after this index.
        edits.replace(index, text.len(), FILTERED);
    }
    edits.finish()
}

/// Filters the value of a command option with a sensitive name:
/// `--password x`. The rule for `key=value` reads `--password=x`.
///
/// A text about an option stays, for example `The --token option is
/// required`.
pub(super) fn options<'a>(text: &'a str, rules: Rules<'_>) -> Cow<'a, str> {
    let work = Work::of(text);
    let bytes = Source::new(text, &work);
    let mut edits = Edits::new(text);
    let mut index = 0;
    while let Some(found) = text.get(index..).and_then(|rest| rest.find("--")) {
        bytes.count(found);
        let start = index + found + 2;
        let name_end = start + bytes.run(start, |byte| is_name(byte) || byte == b':');
        if bytes.is_over() {
            break;
        }
        index = name_end;
        let name = text.get(start..index).unwrap_or_default();
        // The byte before the option, or before its quote.
        let before = start.checked_sub(3).and_then(|at| bytes.get(at)).copied();
        let quote = before.filter(|&byte| byte == b'"' || byte == b'\'');
        let joined = quote.is_none() && before.is_some_and(is_name);
        if joined
            || name.is_empty()
            || name.ends_with(['.', ':'])
            || matches!(rules.text_rule(name), Secret::No | Secret::Common)
        {
            continue;
        }
        if let Some(byte) = quote
            && bytes.get(index) == Some(&b'=')
        {
            // '--password=a b'
            let end = string_end(bytes, index + 1, Quote { byte, slashes: 0 });
            if bytes.is_over() {
                break;
            }
            let value = text.get(index + 1..end).unwrap_or_default();
            if !value.is_empty() && value != FILTERED && rules.is_secret_pair(name, value) {
                edits.replace(index + 1, end, FILTERED);
            }
            index = end;
            continue;
        }
        let closed = quote.is_some() && bytes.get(index) == quote.as_ref();
        let from = index + usize::from(closed);
        let space = bytes.run(from, |byte| byte.is_ascii_whitespace());
        let at = from + space;
        if space == 0 || bytes.get(at) == Some(&b'-') {
            continue;
        }
        let (value, end) = match Quote::at(bytes, at) {
            Some(quote) => (at + quote.len(), string_end(bytes, at + quote.len(), quote)),
            None => (at, at + bytes.run(at, |byte| !byte.is_ascii_whitespace())),
        };
        if bytes.is_over() {
            break;
        }
        let word = text.get(value..end).unwrap_or_default();
        let is_value = !word.is_empty() && word != FILTERED;
        if is_value && (value > at || !is_prose(word)) && rules.is_secret_pair(name, word) {
            edits.replace(value, end, FILTERED);
            index = end;
        }
    }
    if bytes.is_over() {
        // The rule did not read the text after this index.
        edits.replace(index, text.len(), FILTERED);
    }
    edits.finish()
}

/// True for a word of a sentence about an option.
fn is_prose(word: &str) -> bool {
    let word = word.trim_end_matches(|c: char| c.is_ascii_punctuation());
    word.is_empty()
        || [
            "a",
            "an",
            "and",
            "are",
            "argument",
            "as",
            "at",
            "by",
            "can",
            "cannot",
            "does",
            "flag",
            "for",
            "found",
            "has",
            "if",
            "in",
            "is",
            "must",
            "needs",
            "not",
            "of",
            "on",
            "option",
            "options",
            "or",
            "parameter",
            "requires",
            "the",
            "to",
            "value",
            "was",
            "when",
            "will",
            "with",
            "without",
        ]
        .contains(&word)
}
