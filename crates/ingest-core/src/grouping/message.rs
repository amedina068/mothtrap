//! The message of an event with a placeholder for each variable part, for version 2 of the
//! grouping. Version 1 knows only times, ids, addresses and numbers (`normalize_message`). Version 2
//! also knows quoted text, URLs, emails, host names and durations.
//!
//! A placeholder can hide a new error. So a text that can be code, for example `this.props.app`,
//! stays as it is. Then one cause can have two issues, which is the smaller fault.
//!
//! The scanner reads the text one time from the start to the end, so the time is linear.

use super::normalize_message;

const QUOTED: &str = "<str>";
const URL: &str = "<url>";
const EMAIL: &str = "<email>";
const HOST: &str = "<host>";
const DURATION: &str = "<duration>";

/// The starts of the property names that the V8 engine puts into a message: `Cannot read properties
/// of undefined (reading 'price')`. The name is code and not data, so it stays.
const PROPERTY_STARTS: [&str; 2] = ["(reading '", "(setting '"];

/// The longest property name that stays.
const MAX_PROPERTY_BYTES: usize = 128;

/// The last labels of a host name with three labels or more.
const HOST_ENDINGS: [&str; 18] = [
    "com",
    "net",
    "org",
    "edu",
    "gov",
    "mil",
    "io",
    "dev",
    "app",
    "cloud",
    "internal",
    "local",
    "lan",
    "corp",
    "arpa",
    "test",
    "example",
    "localhost",
];

/// The labels before the code of a country, for example `shop.com.mx` and `shop.co.uk`.
const COUNTRY_GROUPS: [&str; 7] = ["com", "co", "org", "net", "gov", "gob", "edu"];

/// The first names of a path in code. `this.socket.io` is not a host name.
const CODE_ROOTS: [&str; 14] = [
    "this",
    "self",
    "window",
    "globalthis",
    "document",
    "process",
    "module",
    "exports",
    "props",
    "state",
    "req",
    "res",
    "request",
    "response",
];

/// The units of a duration.
const UNITS: [&str; 24] = [
    "ns", "us", "µs", "ms", "s", "sec", "secs", "second", "seconds", "m", "min", "mins", "minute", "minutes", "h",
    "hr", "hrs", "hour", "hours", "d", "day", "days", "week", "weeks",
];

/// The units that must touch their number: `5m` is a duration, and `5 m` can be a length.
const SHORT_UNITS: [&str; 3] = ["m", "h", "d"];

/// The message for a hash of version 2.
pub(super) fn normalize(message: &str) -> String {
    normalize_message(&plain(message))
}

/// Puts a placeholder for each quoted text, URL, email, host name and duration.
fn plain(message: &str) -> String {
    let mut scan = Scan {
        text: message,
        at: 0,
        previous: None,
        out: String::with_capacity(message.len()),
        no_close: Vec::new(),
    };
    while let Some(next) = scan.rest().chars().next() {
        let done = match next {
            '(' => scan.property(),
            '"' | '`' | '\'' | '“' | '‘' | '«' => scan.quoted(next),
            _ if is_word(next) && !scan.previous.is_some_and(is_word) => scan.token(),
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

    /// Copies the start of `(reading 'price')`.
    fn property(&mut self) -> bool {
        let rest = self.rest();
        let Some(start) = PROPERTY_STARTS.iter().find(|start| rest.starts_with(**start)) else {
            return false;
        };
        let mut name = rest.bytes().skip(start.len()).take(MAX_PROPERTY_BYTES);
        let Some(length) = name.position(|byte| byte == b'\'') else {
            return false;
        };
        self.copy(start.len() + length + 1);
        true
    }

    fn quoted(&mut self, open: char) -> bool {
        // The apostrophe of `isn't` and of `the user's cart` opens no quoted text.
        if open == '\'' && self.previous.is_some_and(is_word) {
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
        let Some(length) = quoted_length(self.rest(), open, close) else {
            self.no_close.push(close);
            return false;
        };
        self.replace(length, QUOTED);
        true
    }

    /// Reads a text with no space, bracket or quote in it.
    fn token(&mut self) -> bool {
        let rest = self.rest();
        let end = rest.find(ends_token).unwrap_or(rest.len());
        let token = rest.get(..end).unwrap_or_default();

        if token.split_once("://").is_some_and(|(scheme, _)| is_scheme(scheme)) {
            let end = rest.find(ends_url).unwrap_or(rest.len());
            let url = rest.get(..end).unwrap_or_default();
            self.replace(url.trim_end_matches(['.', ',', ';', ':', '!', '?']).len(), URL);
            return true;
        }
        if let Some(length) = duration_length(rest) {
            self.duration(length);
            return true;
        }
        let word = token.trim_end_matches(['.', ':', '!', '?']);
        if is_email(word) {
            self.replace(word.len(), EMAIL);
            return true;
        }
        let host = word.split(['/', ':']).next().unwrap_or_default();
        // `shop.example.com(` is a call of a function.
        if is_host(host) && !rest.get(end..).unwrap_or_default().starts_with('(') {
            self.replace(host.len(), HOST);
            return true;
        }
        self.copy(end);
        true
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

/// True for a host name. A name of two labels is a host name only with `.com`, because `config.app`
/// and `data.org` can be code.
fn is_host(text: &str) -> bool {
    let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-');
    if !text.contains('.') || !text.bytes().all(allowed) {
        return false;
    }
    let labels: Vec<&str> = text.split('.').collect();
    if labels.iter().any(|label| label.is_empty()) {
        return false;
    }
    match labels.as_slice() {
        [root, ..] if CODE_ROOTS.contains(root) => false,
        [_, last] => *last == "com",
        [_, .., group, last] => {
            let country = last.len() == 2 && last.bytes().all(|byte| byte.is_ascii_lowercase());
            HOST_ENDINGS.contains(last) || (country && COUNTRY_GROUPS.contains(group))
        }
        _ => false,
    }
}

/// The length of the duration at the start of the text: `350ms`, `1.4 s`, `2 minutes`, `1h20m`.
fn duration_length(text: &str) -> Option<usize> {
    let mut length = 0;
    while let Some(part) = duration_part(text.get(length..).unwrap_or_default()) {
        length += part;
    }
    // `5m3x` is an id and not a duration.
    let ends = !text.get(length..).unwrap_or_default().starts_with(is_word);
    (length > 0 && ends).then_some(length)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_variable_part_gets_a_placeholder() {
        for (message, plain) in [
            ("Undefined array key \"colour\"", "Undefined array key <str>"),
            ("Cannot open `orders`.", "Cannot open <str>."),
            ("User 'ana' has no role", "User <str> has no role"),
            ("The name “Ana” and «Luis»", "The name <str> and <str>"),
            (
                "The mail to ana.r+shop@mail.example.org bounced",
                "The mail to <email> bounced",
            ),
            (
                "GET https://api.example.com/v1/orders/9?page=2 failed",
                "GET <url> failed",
            ),
            (
                "(https://a.example/x), then redis://cache:6379/0.",
                "(<url>), then <url>.",
            ),
            (
                "getaddrinfo ENOTFOUND db-1.internal.example.com",
                "getaddrinfo ENOTFOUND <host>",
            ),
            ("Could not resolve host: example.com", "Could not resolve host: <host>"),
            (
                "connect to shop.example.com.mx:443 failed",
                "connect to <host>:<num> failed",
            ),
            ("The job took 350ms", "The job took <duration>"),
            ("The job took 1.4 s.", "The job took <duration>."),
            ("The job took 2 minutes and 10 seconds", "The job took <duration>"),
            ("The job took 1h20m", "The job took <duration>"),
            ("Row 17 of 40 at 2026-12-24 10:00:00", "Row <num> of <num> at <date>"),
        ] {
            assert_eq!(normalize(message), plain, "{message}");
        }
    }

    #[test]
    fn a_text_that_can_be_code_stays() {
        for message in [
            "The user's cart isn't valid",
            "Cannot read properties of undefined (reading 'price')",
            "this.socket.io is not a function",
            "window.app is undefined",
            "req.body.name is undefined",
            "shop.example.com() is not a function",
            "config.yml has no key",
            "Class App\\Jobs\\MailJob@handle does not exist",
            "An open \" quote",
            "A cable of x m",
        ] {
            assert_eq!(normalize(message), message);
        }
        // An id with digits keeps the rules of version 1.
        assert_eq!(normalize("order 5m3x"), "order <num>m<num>x");
        assert_eq!(normalize("A cable of 5 m"), "A cable of <num> m");
    }

    #[test]
    fn an_apostrophe_does_not_hide_the_next_words() {
        assert_ne!(
            normalize("The user's cart isn't valid"),
            normalize("The user's bag isn't valid")
        );
    }

    /// The time must be linear. With a search for each quote, one of these texts needs minutes.
    #[test]
    fn a_hostile_text_needs_one_read() {
        let hostile = [
            "'a ",
            "\"",
            "“a ",
            "`",
            "(reading '",
            "1h",
            "a.",
            "a@",
            "a://",
            "\\'",
            "1.",
            "9 s and ",
        ];
        for part in hostile {
            let text = part.repeat(400_000 / part.len());
            let start = std::time::Instant::now();
            assert!(plain(&text).len() <= text.len() * 3);
            assert!(start.elapsed().as_secs() < 5, "{part} needs {:?}", start.elapsed());
        }
    }
}
