//! The secret part of a webhook URL. A person who knows the URL can send
//! messages. For most services the path is the secret, and the host stays.
//! For a Teams workflow and for Google Chat, a parameter is the secret.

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

/// The host of a webhook with its secret in the query: a workflow of Power Automate, which
/// Microsoft Teams uses, and Google Chat. The hosts are the hosts of `alerts::webhook_url`.
pub(super) static QUERY_HOST: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        r"(?i)\.logic\.azure\.(?:com|us|cn)\b",
        r"|\.api\.(?:(?:gov|high)\.)?powerplatform\.(?:com|microsoft\.us|partner\.microsoftonline\.cn)\b",
        r"|\.api\.appsplatform\.us\b",
        r"|(?:\b|%(?:25)*2F)chat\.googleapis\.com\b",
    ))
});

/// A secret parameter of such a webhook and its value. The rules for a key with a value know the
/// usual form. This rule also knows `&` and `=` as `\u0026` and `\u003d` in JSON text, and each
/// character as `%26` or `%2526` in the query of another URL.
static QUERY_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        r"(?i)((?:[?&;]|\\u0026|%(?:25)*(?:26|3F))(?:sig|key|token)(?:=|\\u003d|%(?:25)*3D))",
        r"(?:[A-Z0-9_.~+/=*\-]|\\u003d|\\/|%(?:25)*(?:2B|2D|2E|2F|3D|5F|7E))+",
    ))
});

/// Filters the secret parameters of each webhook that has its secret in the query.
pub(super) fn queries(text: &str) -> Cow<'_, str> {
    let mut edits = Edits::new(text);
    let mut index = 0;
    while let Some(host) = QUERY_HOST.find_at(text, index) {
        let start = host.end();
        let rest = text.get(start..).unwrap_or_default();
        let length = rest
            .find(|character: char| character.is_whitespace() || matches!(character, '"' | '\'' | '`' | '<' | '>'))
            .unwrap_or(rest.len());
        for secret in QUERY_SECRET.captures_iter(rest.get(..length).unwrap_or_default()) {
            if let (Some(whole), Some(name)) = (secret.get(0), secret.get(1)) {
                edits.replace(start + name.end(), start + whole.end(), FILTERED);
            }
        }
        // The search goes on after the URL, so it reads each character one time.
        index = start + length;
    }
    edits.finish()
}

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
    use super::{HINT, QUERY_HOST, paths, queries};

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
    #[test]
    fn the_secret_parameter_goes_away_in_each_form() {
        let teams = "https://a.b.environment.api.powerplatform.com:443/workflows/1/triggers/manual/paths/invoke?api-version=1&sp=%2Frun&sig=";
        for (text, expected) in [
            (format!("{teams}aB-c_1 failed"), format!("{teams}[Filtered] failed")),
            (
                r"https://prod-1.westus.logic.azure.com/x?sv=1.0\u0026sig=aB-c_1".to_owned(),
                r"https://prod-1.westus.logic.azure.com/x?sv=1.0\u0026sig=[Filtered]".to_owned(),
            ),
            (
                r#"{"u":"https:\/\/chat.googleapis.com\/v1\/spaces\/A\/messages?key\u003dK1\u0026token\u003dT1\u003d","b":1}"#.to_owned(),
                r#"{"u":"https:\/\/chat.googleapis.com\/v1\/spaces\/A\/messages?key\u003d[Filtered]\u0026token\u003d[Filtered]","b":1}"#.to_owned(),
            ),
            (
                "u=https%3A%2F%2Fchat.googleapis.com%2Fv1%3Fkey%3DK1%26token%3DT-1%253D&b=1".to_owned(),
                "u=https%3A%2F%2Fchat.googleapis.com%2Fv1%3Fkey%3D[Filtered]%26token%3D[Filtered]&b=1".to_owned(),
            ),
            (
                "u=x.logic.azure.us%252Fw%253Fsv%253D1%2526sig%253DaB%25252Bc%2526b%253D1".to_owned(),
                "u=x.logic.azure.us%252Fw%253Fsv%253D1%2526sig%253D[Filtered]%2526b%253D1".to_owned(),
            ),
            (
                "https://chat.googleapis.com/v1/spaces/A/messages is down. See https://a.test/?key=name".to_owned(),
                "https://chat.googleapis.com/v1/spaces/A/messages is down. See https://a.test/?key=name".to_owned(),
            ),
        ] {
            assert!(QUERY_HOST.is_match(&text), "{text}");
            assert_eq!(queries(&text), expected, "{text}");
            assert_eq!(queries(&expected), expected, "a second pass");
        }
    }
}
