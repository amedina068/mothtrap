//! The message of an event with a placeholder for each variable part, for version 2 of the
//! grouping.
//!
//! A placeholder can hide a new error, because two causes then have one text. So a word stays when
//! there is a doubt: `'config/mail.yml'`, `"card_declined"` and `db.internal` can be the cause. Then
//! one cause can have two issues, which is the smaller fault. These parts get a placeholder: a quoted
//! text with a space, the path of a URL, an email, a time, a duration, an address, a number and an id.
//!
//! - `codes` has the numbers that stay: an exit code, an HTTP status and a port.
//! - `values` and `sql` have the data that a library writes into its messages.
//!
//! The scanner reads the text from the start to the end, and it reads no part again after a search
//! that found nothing. So the time is linear. It stops when the result is long enough.

mod codes;
mod sql;
mod values;

use std::sync::LazyLock;

use regex::Regex;

use sql::{Part as SqlPart, Sql};
use values::NoEnd;

const QUOTED: &str = "<str>";
const PATH: &str = "/<path>";
const EMAIL: &str = "<email>";
const DURATION: &str = "<duration>";
const NUMBER: &str = "<num>";
const ID: &str = "<id>";
const IP: &str = "<ip>";
const VALUE: &str = "<value>";

/// The result with this length tells the cause. The longest message of the SDK events in
/// `tests/fixtures/grouping` has 123 bytes. The limit is on the result and not on the message, so a
/// longer name before the end does not move the cut.
const MAX_RESULT_BYTES: usize = 2 * 1024;

/// The texts before a quoted name of a property: `(reading 'price')` of Chrome, `(evaluating
/// 'order.total')` of Safari and `can't access property "total"` of Firefox. The name is code.
const BEFORE_PROPERTY: [&str; 4] = ["(reading ", "(setting ", "(evaluating ", "property "];

/// A quoted request, for example `GET https://api.example.com/v1` of Guzzle, has the host of the fault.
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// The longest property name with a space that stays.
const MAX_PROPERTY_BYTES: usize = 128;

/// The units of a duration.
const UNITS: [&str; 24] = [
    "ns", "us", "µs", "ms", "s", "sec", "secs", "second", "seconds", "m", "min", "mins", "minute", "minutes", "h",
    "hr", "hrs", "hour", "hours", "d", "day", "days", "week", "weeks",
];

/// The units that must touch their number: `5m` is a duration, and `5 m` can be a length.
const SHORT_UNITS: [&str; 3] = ["m", "h", "d"];

#[expect(
    clippy::expect_used,
    reason = "the pattern is a constant, and each test of a message compiles it"
)]
static FIXED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:",
        r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?",
        r"|[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b",
        r"|\d{1,3}(?:\.\d{1,3}){3}\b",
        r"|(?:[0-9a-fA-F]{0,4}:){2,7}[0-9a-fA-F]{1,4}\b",
        r"|0[xX][0-9a-fA-F]+\b",
        r")",
    ))
    .expect("a valid pattern")
});

/// The message for a hash of version 2.
pub(super) fn normalize(message: &str) -> String {
    scan(message, MAX_RESULT_BYTES)
}

fn scan(message: &str, max_bytes: usize) -> String {
    let mut scan = Scan {
        text: message,
        at: 0,
        previous: None,
        out: String::with_capacity(message.len()),
        no_close: Vec::new(),
        quote_end: 0,
        token_end: 0,
        path_end: 0,
        duration_end: 0,
        no_end: NoEnd::default(),
        sql: Sql::default(),
    };
    while let Some(next) = scan.rest().chars().next()
        && scan.out.len() < max_bytes
    {
        let done = scan.value()
            || match next {
                '"' | '`' | '\'' | '“' | '‘' | '«' => scan.quoted(next),
                _ if is_word(next) && !scan.previous.is_some_and(is_word) => scan.word(next),
                '=' | '<' | '>' | '!' => {
                    let part = scan.sql.operator(scan.previous, scan.rest());
                    scan.sql_values(part)
                }
                ':' => scan.local_address(),
                '/' => scan.path(),
                '?' => scan.query(),
                _ => false,
            };
        if !done {
            scan.copy(next.len_utf8());
        }
    }
    scan.out
}

/// The state of one read of a message.
struct Scan<'a> {
    text: &'a str,
    /// The byte where the next read starts.
    at: usize,
    /// The character before `at`.
    previous: Option<char>,
    out: String,
    /// The end quotes that the rest of the text does not have. So a text of many open quotes needs
    /// one search for each kind of quote, and not one for each quote.
    no_close: Vec<char>,
    /// The end of the quoted text that the scanner is in.
    quote_end: usize,
    /// The end of the text with no space that the scanner is in. It is not a URL and not an email.
    token_end: usize,
    /// The end of the path with no host that the scanner is in, for example `/v1/search`.
    path_end: usize,
    /// The end of the last text that started as a duration but is none.
    duration_end: usize,
    no_end: NoEnd,
    sql: Sql,
}

impl<'a> Scan<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    /// Moves over the next `bytes` and writes nothing.
    fn skip(&mut self, bytes: usize) {
        let text = self.rest().get(..bytes);
        self.previous = text.and_then(|text| text.chars().next_back()).or(self.previous);
        self.at += bytes;
    }

    /// Writes the next `bytes` as they are.
    fn copy(&mut self, bytes: usize) {
        self.out.push_str(self.rest().get(..bytes).unwrap_or_default());
        self.skip(bytes);
    }

    fn replace(&mut self, bytes: usize, placeholder: &str) {
        push_placeholder(&mut self.out, placeholder);
        self.skip(bytes);
    }

    /// Replaces the data value that starts here.
    fn value(&mut self) -> bool {
        let Some(length) = values::length(&self.out, self.rest(), &mut self.no_end) else {
            return false;
        };
        self.replace(length, VALUE);
        true
    }

    /// Replaces the values of a part of an SQL statement.
    fn sql_values(&mut self, part: Option<SqlPart>) -> bool {
        let Some(part) = part else { return false };
        self.copy(part.keep);
        self.replace(part.values, VALUE);
        true
    }

    /// Reads `::1`, the short form of the address of the computer: `connect ECONNREFUSED ::1:5432`.
    fn local_address(&mut self) -> bool {
        const LOCAL: &str = "::1";
        let after = self.rest().strip_prefix(LOCAL);
        let found = after.is_some_and(|after| !after.starts_with(is_word))
            && !self.previous.is_some_and(|char| is_word(char) || char == ':');
        if found {
            self.replace(LOCAL.len(), IP);
        }
        found
    }

    /// Finds the end of a path that starts here. It writes nothing.
    fn path(&mut self) -> bool {
        if self.at >= self.path_end && self.previous.is_none_or(ends_token) {
            let rest = self.rest();
            self.path_end = self.at + rest.find(ends_token).unwrap_or(rest.len());
        }
        false
    }

    /// Drops the query of a path with no host: `url: /v1/search?q=shoes`. The query must have a name
    /// and a `=`, because `/colou?r/` is a regular expression.
    fn query(&mut self) -> bool {
        if self.at >= self.path_end {
            return false;
        }
        let rest = self.rest();
        let is_name = |char: char| char.is_ascii_alphanumeric() || "_-.%[]".contains(char);
        let name = rest.get(1..).unwrap_or_default();
        let after = name.trim_start_matches(is_name);
        if after.len() == name.len() || !after.starts_with('=') {
            return false;
        }
        let end = rest
            .find(|char: char| ends_url(char) || char == '\'')
            .unwrap_or(rest.len());
        let query = rest.get(..end).unwrap_or_default();
        self.skip(query.trim_end_matches(['.', ',', ';', ':', '!', '?']).len());
        true
    }

    /// Replaces a quoted text with a space. A name of a property, a request and an HTTP status stay.
    /// Each other quoted text stays, and the scanner reads its words.
    fn quoted(&mut self, open: char) -> bool {
        // The apostrophe of `isn't` and of `the user's cart` opens no quoted text.
        if self.at < self.quote_end || (open == '\'' && self.previous.is_some_and(is_word)) {
            return false;
        }
        let close = match open {
            '“' => '”',
            '‘' => '’',
            '«' => '»',
            other => other,
        };
        if self.no_close.contains(&close) {
            return false;
        }
        let rest = self.rest();
        let Some(length) = quoted_length(rest, open, close) else {
            self.no_close.push(close);
            return false;
        };
        let text = rest.get(..length).unwrap_or_default();
        let property = length <= MAX_PROPERTY_BYTES && BEFORE_PROPERTY.iter().any(|before| self.out.ends_with(before));
        if text.contains(char::is_whitespace) && !property && !tells_request(text.trim_matches([open, close])) {
            self.replace(length, QUOTED);
            return true;
        }
        self.quote_end = self.at + length;
        false
    }

    /// Reads one word, or a longer text that starts here: a URL, an email, a time or an address.
    fn word(&mut self, first: char) -> bool {
        let rest = self.rest();
        let part = self.sql.word(&self.out, rest);
        if self.sql_values(part) {
            return true;
        }
        if self.at >= self.token_end {
            let token = rest
                .get(..rest.find(ends_token).unwrap_or(rest.len()))
                .unwrap_or_default();
            if token.split_once("://").is_some_and(|(scheme, _)| is_scheme(scheme)) {
                let end = rest.find(ends_url).unwrap_or(rest.len());
                let url = rest.get(..end).unwrap_or_default();
                self.url(url.trim_end_matches(['.', ',', ';', ':', '!', '?']));
                return true;
            }
            let email = token.trim_end_matches(['.', ':', '!', '?']);
            if is_email(email) {
                self.replace(email.len(), EMAIL);
                return true;
            }
            self.token_end = self.at + token.len();
        }
        if first.is_ascii_hexdigit()
            && let Some((length, placeholder)) = fixed(rest)
        {
            self.replace(length, placeholder);
            return true;
        }
        if first.is_ascii_digit() && self.at >= self.duration_end {
            let (length, is_duration) = duration(rest);
            if is_duration {
                self.duration(length);
                return true;
            }
            self.duration_end = self.at + length;
        }
        let length = rest
            .find(|char: char| !is_word(char) && char != '-')
            .unwrap_or(rest.len());
        let run = rest.get(..length).unwrap_or_default();
        if run.bytes().all(|byte| byte.is_ascii_digit()) {
            match codes::length(&self.out, rest) {
                Some(length) => self.copy(length),
                None => self.replace(number_length(rest), NUMBER),
            }
        } else if codes::is_sql_state(&self.out, run) {
            self.copy(length);
        } else if let Some(prefix) = temporary_name(&self.out, run) {
            self.out.push_str(prefix);
            self.out.push_str(ID);
            self.skip(length);
        } else {
            write_run(run, &mut self.out);
            self.skip(length);
        }
        true
    }

    /// Keeps the scheme, the host and the port, which can be the cause. A page of a visitor and a server
    /// of the app are two hosts. The user info, the path and the query go away.
    fn url(&mut self, url: &str) {
        let (scheme, rest) = url.split_once("://").unwrap_or_default();
        let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let host = authority.rsplit('@').next().unwrap_or_default();
        let (host, port) = match host.strip_prefix('[').and_then(|host| host.split_once(']')) {
            Some((_, port)) => (IP, port.strip_prefix(':')),
            None => match host.split_once(':') {
                Some((name, port)) => (name, Some(port)),
                None => (host, None),
            },
        };
        let host = fixed(host).map_or(host, |(_, placeholder)| placeholder);
        self.out.push_str(scheme);
        self.out.push_str("://");
        if host == IP {
            self.out.push_str(IP);
        } else {
            // `web-12.example.com` and `web-13.example.com` are two servers of one kind.
            for (index, label) in host.split('.').enumerate() {
                if index > 0 {
                    self.out.push('.');
                }
                write_run(label, &mut self.out);
            }
        }
        if let Some(port) = port.filter(|port| !port.is_empty()) {
            self.out.push(':');
            self.out.push_str(codes::url_port(port));
        }
        if path.len() > 1 {
            self.out.push_str(PATH);
        }
        self.skip(url.len());
    }

    /// `1 minute and 20 seconds` is one duration.
    fn duration(&mut self, length: usize) {
        let joined = [" and ", ", ", " "].iter().any(|joint| {
            self.out
                .strip_suffix(joint)
                .is_some_and(|text| text.ends_with(DURATION))
        });
        if joined {
            while !self.out.ends_with(DURATION) {
                self.out.pop();
            }
            self.skip(length);
        } else {
            self.replace(length, DURATION);
        }
    }
}

/// Writes a placeholder. A list such as `4, 8, 15` has one, because its length is data too.
fn push_placeholder(out: &mut String, placeholder: &str) {
    const COMMA: &str = ", ";
    if out.strip_suffix(COMMA).is_some_and(|out| out.ends_with(placeholder)) {
        out.truncate(out.len() - COMMA.len());
    } else {
        out.push_str(placeholder);
    }
}

/// True for the quoted texts `GET https://api.example.com/v1` and `404 Not Found`.
fn tells_request(text: &str) -> bool {
    let Some((first, _)) = text.split_once(' ') else {
        return false;
    };
    let status = first.len() == 3 && first.starts_with(['4', '5']) && first.bytes().all(|byte| byte.is_ascii_digit());
    let after = text.get(first.len()..).unwrap_or_default();
    (status && codes::has_reason(after)) || (METHODS.contains(&first) && after.contains("://"))
}

/// The start of the name of a temporary file, when the system made the name: `/tmp/phpAbCdEf` of PHP
/// and `/tmp/tmpk3x9_a2b` of Python.
fn temporary_name(before: &str, run: &str) -> Option<&'static str> {
    if !before.ends_with("/tmp/") || !run.is_ascii() {
        return None;
    }
    let names = [("php", 9), ("tmp", 11)];
    names
        .into_iter()
        .find(|(prefix, length)| run.len() == *length && run.starts_with(prefix))
        .map(|(prefix, _)| prefix)
}

fn is_word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

fn ends_token(char: char) -> bool {
    char.is_whitespace() || "\"'`“”‘’«»()[]{}<>,;=|".contains(char)
}

fn ends_url(char: char) -> bool {
    char.is_whitespace() || "\"`”’»)<>".contains(char)
}

fn is_scheme(text: &str) -> bool {
    text.starts_with(|char: char| char.is_ascii_alphabetic())
        && text
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '+' | '-' | '.'))
}

/// The length of the quoted text at the start, with its two quotes. A `'` before a letter is an
/// apostrophe and not an end.
fn quoted_length(text: &str, open: char, close: char) -> Option<usize> {
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((index, char)) = chars.next() {
        if char == '\\' && open == close {
            chars.next();
        } else if char == close {
            let apostrophe = matches!(close, '\'' | '’') && chars.peek().is_some_and(|(_, next)| is_word(*next));
            if !apostrophe {
                return Some(index + close.len_utf8());
            }
        }
    }
    None
}

fn is_email(word: &str) -> bool {
    let Some((name, domain)) = word.split_once('@') else {
        return false;
    };
    let last = domain.rsplit('.').next().unwrap_or_default();
    !name.is_empty()
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || matches!(char, '.' | '_' | '%' | '+' | '-'))
        && domain.contains('.')
        && domain
            .chars()
            .all(|char| char.is_alphanumeric() || matches!(char, '.' | '-'))
        && last.len() > 1
        && last.chars().all(char::is_alphabetic)
}

/// The time, the UUID, the network address or the `0x` number at the start of the text.
fn fixed(text: &str) -> Option<(usize, &'static str)> {
    let found = FIXED.find(text)?.as_str();
    // `Cafe::add` is a method and not an address.
    if !found.bytes().any(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let placeholder = match found.as_bytes() {
        [b'0', b'x' | b'X', ..] => "<hex>",
        [_, _, _, _, b'-', ..] => "<date>",
        bytes if bytes.contains(&b'-') => "<uuid>",
        _ => IP,
    };
    Some((found.len(), placeholder))
}

/// The length of the number at the start: `42`, `1,234.50` and `1.2.3`.
fn number_length(text: &str) -> usize {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut length = digits(text);
    loop {
        let more = text
            .get(length..)
            .and_then(|rest| rest.strip_prefix(['.', ',']))
            .map_or(0, digits);
        if more == 0 {
            return length;
        }
        length += 1 + more;
    }
}

/// The duration at the start of the text, for example `350ms`, `1.4 s`, `2 minutes` or `1h20m`: its
/// length, and false when the text only starts as a duration. `5m3x` is an id.
fn duration(text: &str) -> (usize, bool) {
    let mut length = 0;
    while let Some(part) = duration_part(text.get(length..).unwrap_or_default()) {
        length += part;
    }
    let ends = !text.get(length..).unwrap_or_default().starts_with(is_word);
    (length, length > 0 && ends)
}

/// The length of one number with its unit.
fn duration_part(text: &str) -> Option<usize> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut number = digits(text);
    if number == 0 {
        return None;
    }
    let decimals = text.get(number..).and_then(|rest| rest.strip_prefix(['.', ',']));
    if let Some(count) = decimals.map(digits).filter(|count| *count > 0) {
        number += 1 + count;
    }
    let rest = text.get(number..).unwrap_or_default();
    let space = usize::from(rest.starts_with(' '));
    let rest = rest.get(space..).unwrap_or_default();
    let length = rest.find(|char: char| !char.is_alphabetic()).unwrap_or(rest.len());
    let unit = rest.get(..length).unwrap_or_default();
    let known = UNITS.contains(&unit) && (space == 0 || !SHORT_UNITS.contains(&unit));
    known.then_some(number + space + length)
}

/// The length of an id of the `nanoid` library. It can have `-` and `_`.
const NANOID_BYTES: usize = 21;

/// A part of a run of letters, digits, `_` and `-`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// A word or a name.
    Name,
    /// Random letters and digits.
    Id,
    /// A short part that is no word, for example `myT`. Next to an id, it belongs to the id.
    Odd,
}

/// The names of a technology with a number of 2 to 4 digits: `utf-16`, `sha-256`, `x86_64`,
/// `iso-8859-1` and `windows-1252`.
const BEFORE_SIZE: [&str; 8] = ["utf", "sha", "aes", "rsa", "x86", "iso", "cp", "windows"];

/// The names of a technology that touch one of the `SIZES`: `sha256`, `Int32`, `x86` and `win32`. The
/// two lists have an end, so a counter such as `x64` makes few issues.
const JOINED_NAMES: [&str; 17] = [
    "sha", "aes", "utf", "base", "int", "uint", "float", "crc", "arm", "amd", "x", "win", "hs", "rs", "es", "ps",
    "hmac",
];
const SIZES: [&str; 10] = ["16", "32", "64", "86", "128", "192", "224", "256", "384", "512"];

/// Writes a run such as `base64_decode` or `ord_9fKxQm`, with a placeholder for each id and each
/// long number.
fn write_run(run: &str, out: &mut String) {
    let mut rest = run;
    while let Some(first) = rest.chars().next() {
        let ascii = first.is_ascii();
        let end = rest.find(|char: char| char.is_ascii() != ascii).unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        if !ascii {
            // The rules for ids know only ASCII letters, and these letters are a word.
            out.push_str(piece);
        } else if let Some((_, placeholder)) = fixed(piece).filter(|(length, _)| *length == piece.len()) {
            out.push_str(placeholder);
        } else {
            write_ascii_run(piece, rest.len() < run.len(), out);
        }
        rest = after;
    }
}

/// `after_letter` is true for the end of a word, for example the `a_42` of `categoría_42`.
fn write_ascii_run(run: &str, after_letter: bool, out: &mut String) {
    if run.len() == NANOID_BYTES && run.bytes().any(|byte| byte.is_ascii_digit()) && is_random(run, 2, 3) {
        push_placeholder(out, ID);
        return;
    }
    let texts: Vec<&str> = run.split(['_', '-']).collect();
    let mut parts: Vec<Part> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| part(text, index > 0))
        .collect();
    join_odd(parts.iter_mut());
    join_odd(parts.iter_mut().rev());
    let mut at = 0;
    let mut previous = Part::Name;
    // The word before the part: it tells what a number is.
    let mut word = if after_letter { "a" } else { "" };
    let mut is_size = false;
    for (index, (text, part)) in texts.iter().zip(parts).enumerate() {
        // `9f_3K` is one id.
        let one_id = previous == Part::Id && part == Part::Id;
        if at > 0 && !one_id {
            out.push_str(run.get(at - 1..at).unwrap_or_default());
        }
        let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        if index > 0 {
            is_size = is_number && (is_size || BEFORE_SIZE.iter().any(|name| word.eq_ignore_ascii_case(name)));
        }
        // `address_1` and `address_2` are two columns.
        let last_digit = index > 0 && is_number && text.len() == 1 && index + 1 == texts.len() && !word.is_empty();
        let stays =
            last_digit || (is_size && text.len() < 5) || (is_number && text.len() < 4 && codes::is_code_word(word));
        match part {
            Part::Id if one_id => {}
            Part::Id if index == 0 => push_placeholder(out, ID),
            Part::Id => out.push_str(ID),
            Part::Name | Part::Odd if stays => out.push_str(text),
            Part::Name | Part::Odd => write_name(text, out),
        }
        previous = part;
        word = if is_number || part == Part::Id { "" } else { text };
        at += text.len() + 1;
    }
}

/// An odd part after an id belongs to the id.
fn join_odd<'a>(parts: impl Iterator<Item = &'a mut Part>) {
    let mut after_id = false;
    for part in parts {
        if after_id && *part == Part::Odd {
            *part = Part::Id;
        }
        after_id = *part == Part::Id;
    }
}

/// Writes a name. A number of 2 digits or more is data, and so is a number before the first letter
/// or alone: `job42`, `web-12`. One digit is a part of the name, for example in `Http2Session` and
/// `db1`, and so is the size of `sha256`.
fn write_name(text: &str, out: &mut String) {
    if is_code(text) {
        out.push_str(text);
        return;
    }
    let mut rest = text;
    while let Some(first) = rest.bytes().next() {
        let digits = first.is_ascii_digit();
        let end = rest
            .find(|char: char| char.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        let before = text.get(..text.len() - rest.len()).unwrap_or_default();
        let size = SIZES.contains(&piece) && has_size(before);
        let data = digits && (before.is_empty() || (piece.len() > 1 && !size));
        out.push_str(if data { NUMBER } else { piece });
        rest = after;
    }
}

/// True when the text ends with one of the `JOINED_NAMES`, as `readUInt` and `HmacSHA` do. `point` and
/// `POINT` do not end with the word `int`.
fn has_size(text: &str) -> bool {
    JOINED_NAMES.iter().any(|name| {
        let Some((before, word)) = text.split_at_checked(text.len().saturating_sub(name.len())) else {
            return false;
        };
        let starts_word = before.is_empty()
            || !before.ends_with(|char: char| char.is_ascii_alphabetic())
            || (word.starts_with(|char: char| char.is_ascii_uppercase())
                && (before.ends_with(|char: char| char.is_ascii_lowercase())
                    || word.ends_with(|char: char| char.is_ascii_lowercase())));
        word.eq_ignore_ascii_case(name) && starts_word
    })
}

/// True for the form of an SQL state, for example `42S02`, `42P01` or `HY000`: it tells the fault.
fn is_code(text: &str) -> bool {
    text.len() == 5
        && !text.bytes().any(|byte| byte.is_ascii_lowercase())
        && (digit_groups(text) == 2 || text.starts_with("HY"))
}

/// True for the characters that Kubernetes puts into the name of a pod: `api-7d9f8b6c5-x2x4z`.
fn is_of_pod(text: &str) -> bool {
    text.bytes().all(|byte| b"bcdfghjklmnpqrstvwxz2456789".contains(&byte))
}

/// `after_prefix` is true for the part after `ord_` or `cus_`.
fn part(text: &str, after_prefix: bool) -> Part {
    let has = |test: fn(&u8) -> bool| text.as_bytes().iter().any(test);
    let (lower, upper) = (has(u8::is_ascii_lowercase), has(u8::is_ascii_uppercase));
    let length = text.len();
    if !lower && !upper {
        return Part::Name;
    }
    if !has(u8::is_ascii_digit) {
        let capital = text.bytes().skip(1).all(|byte| byte.is_ascii_lowercase());
        return if length >= 12 && lower && upper && is_random(text, 2, 5) {
            Part::Id
        } else if length < 2
            || (lower && upper && !capital && length < 6)
            || (after_prefix && length == 5 && is_of_pod(text))
        {
            Part::Odd
        } else {
            Part::Name
        };
    }
    let groups = digit_groups(text);
    let starts_with_digit = text.starts_with(|char: char| char.is_ascii_digit());
    let id = if lower && upper {
        // `Zt4LpaB` can be a name, and `ord_Zt4LpaB` is an id.
        match length {
            0..6 => false,
            6..14 if after_prefix => is_random(text, 1, 2),
            6..14 => is_random(text, 49, 100),
            _ => is_random(text, 2, 3),
        }
    } else {
        (length >= 6 && groups >= 3)
            || (length >= 16 && groups >= 2)
            || (starts_with_digit && groups >= 2 && !is_code(text))
    };
    let hex = length >= 7 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    let pod = after_prefix && is_of_pod(text) && (matches!(length, 8..=10) || (length == 5 && groups > 1));
    if id || hex || pod {
        Part::Id
    } else if length < 6 && ((lower && upper) || starts_with_digit || (after_prefix && is_of_pod(text))) {
        Part::Odd
    } else {
        Part::Name
    }
}

fn digit_groups(text: &str) -> usize {
    text.split(|char: char| !char.is_ascii_digit())
        .filter(|group| !group.is_empty())
        .count()
}

/// True when at most `share` of `of` letters are in words that a person can read: 3 letters or more
/// with a vowel, in the form `word`, `Word` or `WORD`. `NffrFeUfNV2Hib` has only `Hib`.
fn is_random(text: &str, share: usize, of: usize) -> bool {
    let (mut letters, mut readable) = (0, 0);
    let mut rest = text.as_bytes();
    while !rest.is_empty() {
        let capitals = rest.iter().take_while(|byte| byte.is_ascii_uppercase()).count();
        let small = rest.iter().skip(capitals).take_while(|byte| byte.is_ascii_lowercase());
        let length = match (capitals, small.count()) {
            // The last capital of `XMLHttp` starts the next word.
            (2.., 1..) => capitals - 1,
            (_, small) => capitals + small,
        };
        // A byte that is no letter is one step.
        let (word, after) = rest.split_at_checked(length.max(1)).unwrap_or((rest, &[]));
        letters += length;
        if length > 2 && word.iter().any(|byte| b"aeiouyAEIOUY".contains(byte)) {
            readable += length;
        }
        rest = after;
    }
    readable * of <= letters * share
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_variable_part_gets_a_placeholder() {
        for (message, plain) in [
            ("The product 'Blue Shirt' is sold out", "The product <str> is sold out"),
            ("The name “Ana Luz” and «Luis M»", "The name <str> and <str>"),
            (
                "The mail to ana.r+shop@mail.example.org bounced",
                "The mail to <email> bounced",
            ),
            (
                "Duplicate entry 'ana@example.com' for key 'users_email_unique'",
                "Duplicate entry <value> for key 'users_email_unique'",
            ),
            (
                "GET https://api.example.com/v1/orders/9?page=2 failed",
                "GET https://api.example.com/<path> failed",
            ),
            (
                "(https://a.example/x), then redis://ana:pw@cache:6379/0.",
                "(https://a.example/<path>), then redis://cache:6379/<path>.",
            ),
            (
                "No answer from http://10.0.0.1:80/ or http://a.example",
                "No answer from http://<ip>:80 or http://a.example",
            ),
            (
                "Max retries exceeded with url: /v1/search?q=red+shoes&page=2 (Caused by a timeout)",
                "Max retries exceeded with url: /v1/search (Caused by a timeout)",
            ),
            (
                "No route for '/a?filter[x]=1', \"/b?c=d\" or /e?f=g.",
                "No route for '/a', \"/b\" or /e.",
            ),
            ("The job took 350ms", "The job took <duration>"),
            ("The job took 1.4 s.", "The job took <duration>."),
            ("The job took 2 minutes and 10 seconds", "The job took <duration>"),
            ("The job took 1h20m", "The job took <duration>"),
            ("Row 17 of 1,240 at 2026-12-24 10:00:00", "Row <num> of <num> at <date>"),
            ("Late since 2026-12-24T10:00:00.5+02:00", "Late since <date>"),
            ("The total is '12.50'", "The total is '<num>'"),
            (
                "No route to 10.0.0.1:80 and 2001:db8::1",
                "No route to <ip>:80 and <ip>",
            ),
            ("Bad pointer 0x7ffe12", "Bad pointer <hex>"),
            ("A cable of 5 m", "A cable of <num> m"),
            ("Allowed memory size of 128M", "Allowed memory size of <num>M"),
            ("/users/42/orders", "/users/<num>/orders"),
            ("The import returned 4041 rows", "The import returned <num> rows"),
            ("The job has 404 rows", "The job has <num> rows"),
            ("A batch with 500 items failed", "A batch with <num> items failed"),
            ("Un lote con 500 productos", "Un lote con <num> productos"),
            ("Got 512 MB", "Got <num> MB"),
            ("error 42 of 100", "error <num> of <num>"),
            ("Error: 17 is not a function", "Error: <num> is not a function"),
            ("Bad coupon code 48213", "Bad coupon code <num>"),
            ("Bad barcode 482", "Bad barcode <num>"),
            ("No model [App\\User] 4, 8, 15", "No model [App\\User] <num>"),
            ("read ECONNRESET 10.0.0.1:49152", "read ECONNRESET <ip>:<num>"),
            ("connect ECONNREFUSED ::1:5432", "connect ECONNREFUSED <ip>:5432"),
            ("GET http://[::1]:9200/a", "GET http://<ip>:9200/<path>"),
            (
                "Error in app.js:17 and cart.items:42",
                "Error in app.js:<num> and cart.items:<num>",
            ),
            ("Cannot move '/tmp/phpAbCdEf'", "Cannot move '/tmp/php<id>'"),
            ("No file /tmp/tmpk3x9_a2b", "No file /tmp/tmp<id>"),
            (
                "No existe categoría_42 ni sesión_7712",
                "No existe categoría_<num> ni sesión_<num>",
            ),
            ("订单12345不存在", "订单<num>不存在"),
            ("订单5不存在", "订单<num>不存在"),
            ("订单ord_9fKxQm不存在", "订单ord_<id>不存在"),
        ] {
            assert_eq!(normalize(message), plain, "{message}");
        }
    }

    #[test]
    fn a_text_that_can_be_the_cause_stays() {
        for message in [
            "The user's cart isn't valid",
            "Undefined array key \"colour\"",
            "Payment refused: {\"error\":\"card_declined\"}",
            "Unhandled webhook \"invoice.payment_failed\"",
            "Cannot open 'config/mail.yml'",
            "Cannot read properties of undefined (reading 'price')",
            "Cannot read properties of undefined (reading 'first name')",
            "undefined is not an object (evaluating 'order.items.map((item) => item.price)')",
            "can't access property \"first name\", t is undefined",
            "getaddrinfo ENOTFOUND db.internal.example.com",
            "this.socket.io is not a function",
            "Class App\\Jobs\\MailJob@handle does not exist",
            "An open \" quote",
            "Billing API returned 404",
            "Request failed with status code 500",
            "Request failed with 500 status",
            "Gateway returned 502 status code",
            "La API respondió 404",
            "El servicio devolvio 503",
            "Falló con 401",
            "Webhook delivery failed with 401",
            "Upstream error statusCode=404",
            "Bad answer <Response [403]>",
            "[500] Server Error",
            "Nginx said 502 Bad Gateway",
            "GET /api 502 (Bad Gateway)",
            "HTTP/1.1 503",
            "Server refused HTTP/2",
            "Client error: `GET https://api.example.com` gave `404 Not Found`",
            "Minified React error #418",
            "The command failed with exit code 137",
            "The command failed with exit code -1",
            "{\"exit_code\":2}",
            "Worker exited prematurely: signal 9 (SIGKILL)",
            "[Errno 111] Connection refused",
            "El proceso terminó con código de salida 137",
            "SQLSTATE[23505]",
            "Port 5432 is closed",
            "connect to localhost:6379 and shop.example.com.mx:443 failed",
            "connection to server, port 5433 failed",
            "A cable of x m",
            "Is it /v1/search?",
            "Invalid regular expression: /colou?r[/ and /a?b/",
            "No page cart?step=pay",
        ] {
            assert_eq!(normalize(message), message);
        }
    }

    #[test]
    fn an_id_gets_a_placeholder() {
        for id in [
            "01JGK4A9QZ7M2XW3R8TNVB5CDE",
            "01jgk4a9qz7m2xw3r8tnvb5cde",
            "V1StGXR8_Z5jdHi6B-myT",
            "k3-Qb_LJ8d_wfRw7aXv2P",
            "NffrFeUfNV2Hib",
            "1MoBy5LkdIwHu7ixZhnattbh",
            "dQw4w9WgXcQ",
            "deadbeef01",
            "6a4544b",
            "a1b2c3",
            "5m3x",
            "clh3z2k0x0000qzrmn831i7rn",
            "9b74c9897bac770ffc029102a200c5de",
        ] {
            assert_eq!(normalize(&format!("No row {id} here")), "No row <id> here", "{id}");
        }
        for id in ["9fKxQm", "Zt4LpaB", "hW8ncRe", "NffrFeUfNV2Hib", "NffrFeUfNVxHib"] {
            assert_eq!(normalize(&format!("No row ord_{id}.")), "No row ord_<id>.", "{id}");
        }
    }

    #[test]
    fn a_name_with_a_digit_stays() {
        for name in [
            "base64_decode",
            "oauth2_tokens",
            "utf8mb4_unicode_ci",
            "Http2Session",
            "sha256",
            "App\\Jobs\\SyncS3Files",
            "getS3Url",
            "OAuth2Client",
            "log4j2",
            "utf8mb4",
            "HmacSHA512",
            "readUInt32LE",
            "Float64Array",
            "win32",
            "x86",
            "S3",
            "worker-3",
            "db1",
            "ipv4",
            "IPv4",
            "HY000",
            "42S02",
            "42P01",
            "getElementById",
            "XMLHttpRequest",
            "users_CustomerOrders",
            "sync-users-v2",
            "sha-1",
            "sha-256",
            "utf-16",
            "x86_64",
            "aes-256-gcm",
            "iso-8859-15",
            "address_2",
            "error-404",
            "SQLSTATE[P0001]",
            "https://db1.example.com",
        ] {
            assert_eq!(normalize(name), name);
        }
    }

    #[test]
    fn a_counter_in_a_name_gets_a_placeholder() {
        for (name, plain) in [
            ("job1234 of table_2024", "job<num> of table_<num>"),
            ("user42", "user<num>"),
            ("'k97'", "'k<num>'"),
            ("a417b", "a<num>b"),
            ("point64 and POINT32", "point<num> and POINT<num>"),
            ("sha999", "sha<num>"),
            ("order-1001", "order-<num>"),
            ("worker-12", "worker-<num>"),
            ("web-12.example.com", "web-<num>.example.com"),
            ("https://web-12.example.com/a", "https://web-<num>.example.com/<path>"),
            ("ip-10-0-3-7", "ip-<num>-<num>-<num>-<num>"),
            ("api-7d9f8b6c5-x2x4z", "api-<id>"),
            ("api-kqzxbd7f5-hrwtk", "api-<id>"),
            ("log-agent-x2x4z", "log-agent-<id>"),
        ] {
            assert_eq!(normalize(name), plain, "{name}");
        }
    }

    /// The value changes with each event, and the words around it tell the cause.
    #[test]
    fn the_data_of_a_library_gets_a_placeholder() {
        for (message, plain) in [
            (
                "{'type': 'missing', 'loc': ('response', 'email'), 'input': {'id': 1, 'name': \"O'Brien (x)\"}}",
                "{'type': 'missing', 'loc': ('response', 'email'), 'input': <value>}",
            ),
            (
                "Not an integer [type=int_parsing, input_value={'a': 'x...y', input_type=dict]",
                "Not an integer [type=int_parsing, input_value=<value>, input_type=dict]",
            ),
            (
                "DETAIL:  Key (name, shop_id)=(O'Brien (x), 4) already exists.",
                "DETAIL:  Key (name, shop_id)=(<value>) already exists.",
            ),
            (
                "DETAIL:  Failing row contains (2, Table (big), null).",
                "DETAIL:  Failing row contains (<value>).",
            ),
            (
                "invalid input syntax for type integer: \"ana luz\"\nLINE 1: SELECT 'ana'\n               ^",
                "invalid input syntax for type integer: <value>\nLINE <num>: <value>^",
            ),
            (
                "1062 Duplicate entry 'O'Brien' for key 'users.name'",
                "<num> Duplicate entry <value> for key 'users.name'",
            ),
            (
                "E11000 duplicate key error index: email_1 dup key: { email: \"ana luz\" }",
                "E<num> duplicate key error index: email_1 dup key: <value>",
            ),
            (
                "Incorrect integer value: 'ana' for column 'age' at row 1",
                "Incorrect integer value: <value> for column 'age' at row <num>",
            ),
            (
                "Cast to ObjectId failed for value \"a \"b\" (x)\" (type string) at path \"_id\"",
                "Cast to ObjectId failed for value <value> (type string) at path \"_id\"",
            ),
            (
                "1292 Truncated incorrect DOUBLE value: 'ana'",
                "<num> Truncated incorrect DOUBLE value: <value>",
            ),
            (
                "Cast to Number failed for value \"abc\" at path \"age\"",
                "Cast to Number failed for value <value> at path \"age\"",
            ),
            (
                "UNIQUE constraint failed: user.email with params [\"ana@x.com\", 4]:",
                "UNIQUE constraint failed: user.email with params <value>:",
            ),
            (
                "[SQL: INSERT INTO users (name) VALUES (%(name)s)]\n[parameters: {'name': 'ana]'}]\nThe disk is full",
                "[SQL: INSERT INTO users (name) VALUES <value>]\n[parameters: <value>]\nThe disk is full",
            ),
            (
                "Failed query: insert into \"users\" (\"name\") values ($1)\nparams: ana, 4",
                "Failed query: insert into \"users\" (\"name\") values <value>\nparams: <value>",
            ),
        ] {
            assert_eq!(normalize(message), plain, "{message}");
        }
        // With no value of a library, the words stay.
        for message in [
            "Unknown value: card_declined",
            "Invalid config value: \"smtp\"",
            "No handler for value \"refunded\"",
            "The input is empty",
            "f(x)=y",
            "No params: a",
        ] {
            assert_eq!(normalize(message), message);
        }
    }

    #[test]
    fn a_value_of_an_sql_statement_gets_a_placeholder() {
        // Laravel puts the values into the SQL with no quotes.
        for (sql, plain) in [
            (
                "insert into `users` (`name`, `email`) values (Ana (b, ana@example.com)",
                "insert into `users` (`name`, `email`) values <value>",
            ),
            (
                "select * from `users` where `name` = Black and White, big and `users`.`age` > 4 limit 1",
                "select * from `users` where `name` = <value> and `users`.`age` > <value> limit <num>",
            ),
            (
                "update \"p\" set \"name\" = Blue Shirt, \"at\" = 2026-12-24 10:00:00 where \"id\" = 5",
                "update \"p\" set \"name\" = <value>, \"at\" = <value> where \"id\" = <value>",
            ),
            (
                "select * from `p` where (`a` like %x% or `b` is null) and `id` in (1, 2) order by `id` asc",
                "select * from `p` where (`a` like <value> or `b` is null) and `id` in <value> order by `id` asc",
            ),
            (
                "select * from `a` where `id` in (select `a_id` from `b` where `c` = `a`.`c` and `d` = x)",
                "select * from `a` where `id` in (select `a_id` from `b` where `c` = `a`.`c` and `d` = <value>)",
            ),
        ] {
            let message = |sql: &str| format!("Server has gone away (Connection: mysql, SQL: {sql}");
            assert_eq!(normalize(&message(sql)), message(plain), "{sql}");
        }
        for (message, plain) in [
            (
                "insert into `users` (`name`) values ('O''Brien'), ('b)') - SQLITE_FULL: disk is full",
                "insert into `users` (`name`) values <value> - SQLITE_FULL: disk is full",
            ),
            (
                "SELECT * FROM users WHERE name='ana luz' AND age>=4 failed: no table",
                "SELECT * FROM users WHERE name=<value> AND age>=<value> failed: no table",
            ),
            (
                "Cannot update the cart: total = high",
                "Cannot update the cart: total = high",
            ),
        ] {
            assert_eq!(normalize(message), plain, "{message}");
        }
    }

    #[test]
    fn an_apostrophe_does_not_hide_the_next_words() {
        assert_ne!(
            normalize("The user's cart isn't valid"),
            normalize("The user's bag isn't valid")
        );
    }

    /// The time must be linear. Each text is two parts that repeat, and an end that breaks the last
    /// read. With a second read of each part, 8 times more text needs 64 times more time.
    #[test]
    fn a_hostile_text_needs_one_read() {
        const TEXTS: [&str; 18] = [
            "'a ", ",'a", "\"", "“a", "\\'", "1h1,", "1 s1,", "1s/", "a.com:", "a@", "a://", "1.", "a-", "aB1", "0x1",
            "/", "?a", "?a=",
        ];
        const VALUES: [&str; 20] = [
            "select a ",
            "where ",
            "SQL: ",
            "= ",
            " and b",
            "values (",
            "in (",
            "('",
            ")=(",
            "LINE 1: ",
            "'input': ",
            "input_value=",
            "Incorrect value: '",
            "Cast to for value \"",
            " (type",
            "ñ",
            "a_1",
            "10.0.0.1:1",
            ", 1",
            "code ",
        ];
        const SMALL: usize = 512;
        let pairs = |parts: &'static [&'static str]| parts.iter().flat_map(|a| parts.iter().map(move |b| (*a, *b)));
        for (a, b) in pairs(&TEXTS).chain(pairs(&VALUES)) {
            let text = |bytes: usize| format!("{a}{b}").repeat(bytes / (a.len() + b.len())) + "1 sx";
            let texts = [text(SMALL), text(SMALL * 8)];
            // The shortest of some runs has no noise of the computer.
            let ratio = || {
                let [small, large] = texts.each_ref().map(|text| {
                    let times = (0..2).map(|_| {
                        let start = std::time::Instant::now();
                        std::hint::black_box(scan(text, usize::MAX));
                        start.elapsed()
                    });
                    times.min().unwrap_or_default()
                });
                large.as_secs_f64() / small.as_secs_f64()
            };
            // The ratio is less than 16 for each pair, and the first run is enough on a free computer. A busy
            // computer needs more runs. A second read of each part fails all of them.
            assert!((0..200).any(|_| ratio() < 24.0), "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_long_message_has_a_cut_that_does_not_move() {
        let message = |order: &str| format!("Order {order}: {}", "a word and ".repeat(700));
        let long = normalize(&message("5"));
        assert!(long.len() < MAX_RESULT_BYTES + 100);
        assert_eq!(long, normalize(&message("1234567890")));
        assert_eq!(normalize(&"a".repeat(8_192)).len(), 8_192);
    }
}
