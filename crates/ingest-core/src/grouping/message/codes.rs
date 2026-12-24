//! The numbers of a message that tell the cause: an exit code, an HTTP status and a port. The other
//! numbers are data.
//!
//! The rule reads the word before the number, and not the sentence: `exit code 137`, `error #418`,
//! `statusCode=404` and `[Errno 111]` have a word that means a code. A code has 3 digits or less. A
//! longer number after such a word can be the code of a coupon or of a person.

/// The words that mean a code in each form: `code 1`, `exit_code: 1` and `"status":500`.
const CODES: [&str; 10] = [
    "code", "status", "errno", "signal", "exit", "exited", "código", "codigo", "estado", "salida",
];

/// The words that can come before an HTTP status and before other numbers. After them, only a status
/// of an error stays.
const BEFORE_STATUS: [&str; 15] = [
    "http",
    "response",
    "returned",
    "responded",
    "answered",
    "received",
    "got",
    "with",
    "con",
    "respondió",
    "respondio",
    "devolvió",
    "devolvio",
    "recibió",
    "recibio",
];

/// The systems give the higher ports to the clients, so they change with each connection.
const CLIENT_PORTS: u32 = 32_768;

/// The last part of a host name in a text with no scheme. `app.js:17` and `users.id:42` are no hosts.
const TOP_LEVELS: [&str; 16] = [
    "com",
    "net",
    "org",
    "io",
    "dev",
    "app",
    "ai",
    "cloud",
    "internal",
    "local",
    "localdomain",
    "lan",
    "test",
    "example",
    "svc",
    "mx",
];

/// The words that end in `s` and name no things: `code 1 is` and `500 status`, and not `200 rows`.
const NO_THINGS: [&str; 7] = ["is", "was", "has", "does", "as", "this", "status"];

/// The length of the number at the start of `rest` when it tells the cause.
pub(super) fn length(before: &str, rest: &str) -> Option<usize> {
    let length = rest.bytes().take_while(u8::is_ascii_digit).count();
    let number: u32 = rest.get(..length)?.parse().ok()?;
    let after = rest.get(length..)?;
    let decimals = after
        .strip_prefix(['.', ','])
        .filter(|rest| rest.starts_with(|char: char| char.is_ascii_digit()));
    if ends_with(before, "http/") && length == 1 {
        // `HTTP/2` and `HTTP/1.1`.
        return Some(decimals.map_or(length, |_| length + 2));
    }
    if decimals.is_some() {
        return None;
    }
    let (word, marks) = word_before(before);
    let port = (1..CLIENT_PORTS).contains(&number) && (is(word, "port") || is_host(before));
    let status = length == 3 && (400..600).contains(&number);
    let code = match length {
        1..=3 => {
            CODES.iter().any(|known| is(word, known))
                // `Error: 17 is not a function` has a value.
                || (is(word, "error") && (status || !marks.contains(':')))
                || (status && is_status(before, word, after))
        }
        5 => is(word, "sqlstate"),
        _ => false,
    };
    (port || (code && !counts_things(after))).then_some(length)
}

/// True for the state of `SQLSTATE[P0001]`.
pub(super) fn is_sql_state(before: &str, run: &str) -> bool {
    run.len() == 5 && ends_with(before, "sqlstate[")
}

/// True for a word that means a code, also before a `-` or a `_`: `error-404`.
pub(super) fn is_code_word(word: &str) -> bool {
    is(word, "error") || CODES.iter().any(|known| is(word, known))
}

/// True for the number of an error of HTTP: `failed with 500`, `Response [403]`, `404 Not Found` and
/// `HTTP/1.1 500`.
fn is_status(before: &str, word: &str, after: &str) -> bool {
    let in_brackets = after.starts_with(']')
        && before
            .strip_suffix('[')
            .is_some_and(|before| before.is_empty() || before.ends_with(' '));
    let version = before
        .trim_end()
        .trim_end_matches(|char: char| char.is_ascii_digit() || char == '.');
    BEFORE_STATUS.iter().any(|known| is(word, known))
        || in_brackets
        || has_reason(after)
        || (version.len() < before.trim_end().len() && ends_with(version, "http/"))
}

/// True for the text after a status that has the reason: ` Not Found` and ` (Not Found)`.
pub(super) fn has_reason(after: &str) -> bool {
    let mut chars = after.strip_prefix(" (").unwrap_or(after).chars();
    let space = after.starts_with(" (") || chars.next() == Some(' ');
    space
        && chars.next().is_some_and(|char| char.is_ascii_uppercase())
        && chars.next().is_some_and(|char| char.is_ascii_lowercase())
}

/// True for the text after a count: ` rows`, ` MB` and ` of 100`.
fn counts_things(after: &str) -> bool {
    let Some(after) = after.strip_prefix(' ') else {
        return false;
    };
    let length = after
        .find(|char: char| !char.is_ascii_alphabetic())
        .unwrap_or(after.len());
    let word = after.get(..length).unwrap_or_default();
    let things = word.ends_with('s') && word.starts_with(|char: char| char.is_ascii_lowercase());
    word == "of" || (things && !NO_THINGS.contains(&word)) || (length <= 3 && word.ends_with('B'))
}

/// The word before the number, and the marks between the two.
fn word_before(before: &str) -> (&str, &str) {
    const MAX_MARKS: usize = 4;
    const MAX_LETTERS: usize = 24;
    let is_mark = |char: char| " :=#[(\"'`-".contains(char);
    let marks = before
        .chars()
        .rev()
        .take(MAX_MARKS)
        .take_while(|char| is_mark(*char))
        .count();
    // Each mark has one byte.
    let (text, marks) = before.split_at(before.len() - marks);
    let letters = text
        .chars()
        .rev()
        .take(MAX_LETTERS)
        .take_while(|char| char.is_alphabetic());
    let start = text.len() - letters.map(char::len_utf8).sum::<usize>();
    (text.get(start..).unwrap_or_default(), marks)
}

/// True when the word is the known word, or when it ends with it as `statusCode` does. `barcode` and
/// `report` do not count.
fn is(word: &str, known: &str) -> bool {
    let Some(start) = word.len().checked_sub(known.len()) else {
        return false;
    };
    let tail = word.get(start..).unwrap_or_default();
    let new_word = || {
        tail.starts_with(|char: char| char.is_ascii_uppercase()) && word.bytes().any(|byte| byte.is_ascii_lowercase())
    };
    tail.eq_ignore_ascii_case(known) && (start == 0 || new_word())
}

/// True when the text ends with an address or a host name, and a `:`.
fn is_host(before: &str) -> bool {
    let Some(before) = before.strip_suffix(':') else {
        return false;
    };
    if before.ends_with("<ip>") || before.ends_with("<ip>]") {
        return true;
    }
    let host = before
        .rsplit(|char: char| !char.is_ascii_alphanumeric() && char != '.' && char != '-')
        .next()
        .unwrap_or_default();
    let path = before
        .strip_suffix(host)
        .is_some_and(|before| before.ends_with(['/', '\\']));
    let last = host.rsplit_once('.').map(|(_, last)| last);
    !path && (host.eq_ignore_ascii_case("localhost") || last.is_some_and(|last| TOP_LEVELS.contains(&last)))
}

/// The port of a URL as the hash has it: `:5432`, or `:<num>` for the port of a client.
pub(super) fn url_port(port: &str) -> &str {
    match port.parse::<u32>() {
        Ok(number) if number < CLIENT_PORTS => port,
        _ => super::NUMBER,
    }
}

fn ends_with(text: &str, end: &str) -> bool {
    let start = text.len().checked_sub(end.len());
    start
        .and_then(|start| text.get(start..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
}
