//! The message of an event with a placeholder for each variable part, for version 2 of the
//! grouping.
//!
//! A placeholder can hide a new error, because two causes then have one text. So a word stays when
//! there is a doubt: `'config/mail.yml'`, `"card_declined"` and `db.internal` can be the cause. Then
//! one cause can have two issues, which is the smaller fault. These parts get a placeholder: a quoted
//! text with a space, the path of a URL, an email, a time, a duration, an address, a number and an id.
//!
//! The scanner reads the text from the start to the end, and it reads no part again after a search
//! that found nothing. So the time is linear. It stops when the result is long enough.

use std::sync::LazyLock;

use regex::Regex;

const QUOTED: &str = "<str>";
const PATH: &str = "/<path>";
const EMAIL: &str = "<email>";
const DURATION: &str = "<duration>";
const NUMBER: &str = "<num>";
const ID: &str = "<id>";

/// The result with this length tells the cause. The longest message of the SDK events in
/// `tests/fixtures/grouping` has 123 bytes. The limit is on the result and not on the message, so a
/// longer name before the end does not move the cut.
const MAX_RESULT_BYTES: usize = 2 * 1024;

/// The texts before a quoted name of a property: `(reading 'price')` of Chrome, `(evaluating
/// 'order.total')` of Safari and `can't access property "total"` of Firefox. The name is code.
const BEFORE_PROPERTY: [&str; 4] = ["(reading ", "(setting ", "(evaluating ", "property "];

/// The texts before an HTTP status. `The API returned 404` and `The API returned 500` are two causes.
const BEFORE_STATUS: [&str; 6] = ["returned ", "status ", "status: ", "code ", "code: ", "HTTP "];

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
        duration_end: 0,
    };
    while let Some(next) = scan.rest().chars().next()
        && scan.out.len() < max_bytes
    {
        let done = match next {
            '"' | '`' | '\'' | '“' | '‘' | '«' => scan.quoted(next),
            _ if is_word(next) && !scan.previous.is_some_and(is_word) => scan.word(next),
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
    /// The end of the last text that started as a duration but is none.
    duration_end: usize,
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
        self.out.push_str(placeholder);
        self.skip(bytes);
    }

    /// Replaces a quoted text with a space. Each other quoted text stays, and the scanner reads its
    /// words.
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
        if text.contains(char::is_whitespace) && !property {
            self.replace(length, QUOTED);
            return true;
        }
        self.quote_end = self.at + length;
        false
    }

    /// Reads one word, or a longer text that starts here: a URL, an email, a time or an address.
    fn word(&mut self, first: char) -> bool {
        let rest = self.rest();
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
            let length = number_length(rest);
            let error_status = length == 3 && matches!(first, '4' | '5');
            if error_status && BEFORE_STATUS.iter().any(|before| self.out.ends_with(before)) {
                self.copy(length);
            } else {
                self.replace(length, NUMBER);
            }
        } else {
            write_run(run, &mut self.out);
            self.skip(length);
        }
        true
    }

    /// Keeps the scheme and the host, which can be the cause. A page of a visitor and a server of the
    /// app are two hosts. The user info, the port, the path and the query go away.
    fn url(&mut self, url: &str) {
        let (scheme, rest) = url.split_once("://").unwrap_or_default();
        let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let host = authority.rsplit('@').next().unwrap_or_default();
        let host = match fixed(host) {
            Some((_, placeholder)) => placeholder,
            None => host.split(':').next().unwrap_or_default(),
        };
        for part in [scheme, "://", host, if path.len() > 1 { PATH } else { "" }] {
            self.out.push_str(part);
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
        _ => "<ip>",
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

/// Writes a run such as `base64_decode` or `ord_9fKxQm`, with a placeholder for each id and each
/// long number.
fn write_run(run: &str, out: &mut String) {
    if !run.is_ascii() || run.len() < 2 {
        out.push_str(run);
        return;
    }
    if run.len() == NANOID_BYTES && run.bytes().any(|byte| byte.is_ascii_digit()) && is_random(run, 2, 3) {
        out.push_str(ID);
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
    for (text, part) in texts.iter().zip(parts) {
        // `9f_3K` is one id.
        let one_id = previous == Part::Id && part == Part::Id;
        if at > 0 && !one_id {
            out.push_str(run.get(at - 1..at).unwrap_or_default());
        }
        match part {
            Part::Id if one_id => {}
            Part::Id => out.push_str(ID),
            Part::Name | Part::Odd => write_name(text, out),
        }
        previous = part;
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

/// Writes a name. A number of 4 digits or more is data, and so is a number before the first letter
/// or alone. The number of `sha256` and `Http2Session` is a part of the name.
fn write_name(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(first) = rest.bytes().next() {
        let digits = first.is_ascii_digit();
        let end = rest
            .find(|char: char| char.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        let data = digits && (piece.len() > 3 || (rest.len() == text.len() && !is_code(text)));
        out.push_str(if data { NUMBER } else { piece });
        rest = after;
    }
}

/// True for the form of an SQL state, for example `42S02` or `42P01`: it tells the fault.
fn is_code(text: &str) -> bool {
    text.len() == 5 && digit_groups(text) == 2 && !text.bytes().any(|byte| byte.is_ascii_lowercase())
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
        } else if length < 2 || (lower && upper && !capital && length < 6) {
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
    if id || hex {
        Part::Id
    } else if length < 6 && ((lower && upper) || starts_with_digit) {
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
                "Duplicate entry '<email>' for key 'users_email_unique'",
            ),
            (
                "GET https://api.example.com/v1/orders/9?page=2 failed",
                "GET https://api.example.com/<path> failed",
            ),
            (
                "(https://a.example/x), then redis://ana:pw@cache:6379/0.",
                "(https://a.example/<path>), then redis://cache/<path>.",
            ),
            (
                "connect to shop.example.com.mx:443 failed",
                "connect to shop.example.com.mx:<num> failed",
            ),
            (
                "No answer from http://10.0.0.1:80/ or http://a.example",
                "No answer from http://<ip> or http://a.example",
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
                "No route to <ip>:<num> and <ip>",
            ),
            ("Bad pointer 0x7ffe12", "Bad pointer <hex>"),
            ("A cable of 5 m", "A cable of <num> m"),
            ("Allowed memory size of 128M", "Allowed memory size of <num>M"),
            ("/users/42/orders", "/users/<num>/orders"),
            ("The import returned 4041 rows", "The import returned <num> rows"),
            ("The job has 404 rows", "The job has <num> rows"),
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
            "A cable of x m",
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
            "I18nService",
            "X509Certificate",
            "log4j2",
            "i18n",
            "ipv4",
            "IPv4",
            "HY000",
            "42S02",
            "42P01",
            "getElementById",
            "XMLHttpRequest",
            "users_CustomerOrders",
            "sync-users-v2",
        ] {
            assert_eq!(normalize(name), name);
        }
        assert_eq!(normalize("job1234 of table_2024"), "job<num> of table_<num>");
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
        const PARTS: [&str; 15] = [
            "'a ", ",'a", "\"", "“a", "\\'", "1h1,", "1 s1,", "1s/", "a.com:", "a@", "a://", "1.", "a-", "aB1", "0x1",
        ];
        const SMALL: usize = 1_024;
        for a in PARTS {
            for b in PARTS {
                let text = |bytes: usize| format!("{a}{b}").repeat(bytes / (a.len() + b.len())) + "1 sx";
                let texts = [text(SMALL), text(SMALL * 8)];
                // The shortest of some runs has no noise of the computer.
                let ratio = || {
                    let [small, large] = texts.each_ref().map(|text| {
                        let times = (0..5).map(|_| {
                            let start = std::time::Instant::now();
                            std::hint::black_box(scan(text, usize::MAX));
                            start.elapsed()
                        });
                        times.min().unwrap_or_default()
                    });
                    large.as_secs_f64() / small.as_secs_f64()
                };
                assert!((0..5).any(|_| ratio() < 24.0), "{a:?} {b:?}");
            }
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
