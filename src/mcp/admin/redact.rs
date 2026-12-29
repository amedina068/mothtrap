//! Removes secrets from text that an instance-admin tool returns, as `RedactsSecrets` in the PHP
//! app: bearer tokens, Sanctum token values, `base64:` keys, AWS access key ids, Telegram bot
//! tokens, Sentry DSN keys, the values of `password`, `token`, `secret`, `signature`, `sig` and `key`
//! parameters, private keys, and the values of the secret settings (`APP_KEY`, the passwords of
//! the database and mail, and the client secret of single sign-on).

const REDACTED: &str = "[redacted]";

/// The parameter names whose values are secret. The match ignores the case.
const SECRET_NAMES: [&str; 10] = [
    "password",
    "passwd",
    "pwd",
    "token",
    "secret",
    "signature",
    // The signature in the URL of a Teams workflow. It comes after the longer name.
    "sig",
    "api_key",
    "apikey",
    "key",
];

pub fn redact(text: &str) -> String {
    let text = bearer(text);
    let text = sanctum(&text);
    let text = prefixed(
        &text,
        "base64:",
        |byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='),
        20,
    );
    let text = aws_keys(&text);
    let text = telegram_tokens(&text);
    let text = dsn_keys(&text);
    let text = parameters(&text);
    let text = private_keys(&text);

    secret_values()
        .iter()
        .fold(text, |text, secret| text.replace(secret.as_str(), REDACTED))
}

/// The values of the secret settings with at least 6 characters.
fn secret_values() -> Vec<String> {
    let mut values = vec![crate::support::crypto::app_key()];

    for name in [
        "DB_PASSWORD",
        "REDIS_PASSWORD",
        "MAIL_PASSWORD",
        "AWS_SECRET_ACCESS_KEY",
        "OIDC_CLIENT_SECRET",
    ] {
        values.push(std::env::var(name).unwrap_or_default());
    }

    values.retain(|value| value.len() >= 6);

    values
}

/// `Bearer <token>` keeps the word and loses the token.
fn bearer(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut search = 0;

    while let Some(found) = lower[search..].find("bearer") {
        let start = search + found;
        let mut index = start + "bearer".len();
        let spaces = index;

        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }

        let value_start = index;

        while index < bytes.len() && (bytes[index].is_ascii_alphanumeric() || b"._~+/=|-".contains(&bytes[index])) {
            index += 1;
        }

        if value_start > spaces && index > value_start {
            output.push_str(&text[copied..value_start]);
            output.push_str(REDACTED);
            copied = index;
        }

        search = index.max(start + 1);
    }

    output.push_str(&text[copied..]);

    output
}

/// `<digits>|<20 or more letters and digits>`, the plain text of a Sanctum token.
fn sanctum(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;

    while index < bytes.len() {
        let boundary = index == 0 || !is_word(bytes[index - 1]);

        if boundary && bytes[index].is_ascii_digit() {
            let mut end = index;

            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }

            if end < bytes.len() && bytes[end] == b'|' {
                let mut value = end + 1;

                while value < bytes.len() && bytes[value].is_ascii_alphanumeric() {
                    value += 1;
                }

                if value - end > 20 {
                    output.push_str(&text[copied..index]);
                    output.push_str(REDACTED);
                    copied = value;
                    index = value;
                    continue;
                }
            }

            index = end.max(index + 1);
            continue;
        }

        index += 1;
    }

    output.push_str(&text[copied..]);

    output
}

/// A prefix and a run of at least `minimum` allowed bytes after it.
fn prefixed(text: &str, prefix: &str, allowed: impl Fn(u8) -> bool, minimum: usize) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut search = 0;

    while let Some(found) = text[search..].find(prefix) {
        let start = search + found;
        let mut end = start + prefix.len();

        while end < bytes.len() && allowed(bytes[end]) {
            end += 1;
        }

        if end - start - prefix.len() >= minimum {
            output.push_str(&text[copied..start]);
            output.push_str(REDACTED);
            copied = end;
        }

        search = end.max(start + 1);
    }

    output.push_str(&text[copied..]);

    output
}

/// A Telegram bot token: the digits of the bot ID, a colon, and 35 or more letters, digits, `_`
/// or `-`. The digits start at a word boundary or right after `bot`, as in a Bot API URL.
fn telegram_tokens(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;

    while index < bytes.len() {
        let after_bot = index >= 3 && bytes[index - 3..index].eq_ignore_ascii_case(b"bot");
        let boundary = index == 0 || !is_word(bytes[index - 1]) || after_bot;

        if !boundary || !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }

        let mut colon = index;

        while colon < bytes.len() && bytes[colon].is_ascii_digit() {
            colon += 1;
        }

        let mut end = colon + 1;

        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'-')) {
            end += 1;
        }

        if colon < bytes.len() && bytes[colon] == b':' && end - colon > 35 {
            output.push_str(&text[copied..index]);
            output.push_str(REDACTED);
            copied = end;
            index = end;
        } else {
            index = colon.max(index + 1);
        }
    }

    output.push_str(&text[copied..]);

    output
}

/// An AWS access key id: `AKIA` or `ASIA` and 16 capital letters or digits.
fn aws_keys(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;

    while index + 20 <= bytes.len() {
        let head = &bytes[index..index + 4];
        let boundary_before = index == 0 || !is_word(bytes[index - 1]);
        let boundary_after = index + 20 == bytes.len() || !is_word(bytes[index + 20]);
        let body = bytes[index + 4..index + 20]
            .iter()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());

        if (head == b"AKIA" || head == b"ASIA") && boundary_before && boundary_after && body {
            output.push_str(&text[copied..index]);
            output.push_str(REDACTED);
            copied = index + 20;
            index += 20;
            continue;
        }

        index += 1;
    }

    output.push_str(&text[copied..]);

    output
}

/// The key of a Sentry DSN: `http(s)://<32 hex>@`.
fn dsn_keys(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut search = 0;

    while let Some(found) = text[search..].find("://") {
        let start = search + found + 3;
        let before = &bytes[..search + found];
        let is_http = ends_with_ignore_case(before, b"http") || ends_with_ignore_case(before, b"https");
        let end = start + 32;

        if is_http && end < bytes.len() && bytes[start..end].iter().all(u8::is_ascii_hexdigit) && bytes[end] == b'@' {
            output.push_str(&text[copied..start]);
            output.push_str(REDACTED);
            copied = end;
        }

        search = start;
    }

    output.push_str(&text[copied..]);

    output
}

/// Whether `bytes` ends with `suffix`, with no regard to the ASCII case. It reads only the last
/// bytes, so a text with many `://` stays linear.
fn ends_with_ignore_case(bytes: &[u8], suffix: &[u8]) -> bool {
    bytes.len() >= suffix.len() && bytes[bytes.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// `name=value`, `name: value` and `"name": "value"` for each secret name.
fn parameters(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;

    while index < bytes.len() {
        let Some(name) = SECRET_NAMES
            .iter()
            .find(|name| lower.as_bytes()[index..].starts_with(name.as_bytes()))
        else {
            index += 1;
            continue;
        };
        let mut cursor = index + name.len();

        if cursor < bytes.len() && matches!(bytes[cursor], b'"' | b'\'') {
            cursor += 1;
        }

        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }

        if cursor >= bytes.len() || !matches!(bytes[cursor], b'=' | b':') {
            index += 1;
            continue;
        }

        cursor += 1;

        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }

        if cursor < bytes.len() && matches!(bytes[cursor], b'"' | b'\'') {
            cursor += 1;
        }

        let value_start = cursor;

        while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() && !b"\"'&,;".contains(&bytes[cursor]) {
            cursor += 1;
        }

        if cursor > value_start && text.is_char_boundary(value_start) && text.is_char_boundary(cursor) {
            output.push_str(&text[copied..value_start]);
            output.push_str(REDACTED);
            copied = cursor;
        }

        index = cursor.max(index + 1);
    }

    output.push_str(&text[copied..]);

    output
}

/// The body of a PEM block: `-----BEGIN X-----` ... `-----END X-----`.
fn private_keys(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(begin) = rest.find("-----BEGIN ") {
        let Some(header_end) = rest[begin + 11..].find("-----").map(|at| begin + 11 + at + 5) else {
            break;
        };
        let Some(end) = rest[header_end..].find("-----END ").map(|at| header_end + at) else {
            break;
        };

        output.push_str(&rest[..header_end]);
        output.push_str(REDACTED);
        rest = &rest[end..];
    }

    output.push_str(rest);

    output
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::{bearer, dsn_keys, parameters, private_keys, sanctum, telegram_tokens};

    #[test]
    fn each_kind_of_secret_is_removed() {
        assert_eq!(
            bearer("Authorization: Bearer 1|abc.def"),
            "Authorization: Bearer [redacted]"
        );
        assert_eq!(
            sanctum("token 12|abcdefghijklmnopqrstuvwxyz end"),
            "token [redacted] end"
        );
        assert_eq!(
            parameters("failed with secret=abc123secret and password: hunter2"),
            "failed with secret=[redacted] and password: [redacted]"
        );
        assert_eq!(
            dsn_keys("https://0123456789abcdef0123456789abcdef@host/1"),
            "https://[redacted]@host/1"
        );
        assert_eq!(
            private_keys("-----BEGIN KEY-----\nabc\n-----END KEY-----"),
            "-----BEGIN KEY-----[redacted]-----END KEY-----"
        );
    }

    #[test]
    fn a_telegram_bot_token_is_removed() {
        let token = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw0";

        assert_eq!(
            telegram_tokens(&format!("POST https://api.telegram.org/bot{token}/sendMessage failed")),
            "POST https://api.telegram.org/bot[redacted]/sendMessage failed"
        );
        assert_eq!(
            telegram_tokens(&format!("token {token}, again {token}")),
            "token [redacted], again [redacted]"
        );
        // A time, a port or a short value is not a token.
        for text in [
            "at 12:30:15",
            "localhost:8080",
            "1:short-value",
            "x123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw0",
        ] {
            assert_eq!(telegram_tokens(text), text);
        }
    }

    #[test]
    fn a_dsn_key_is_found_with_any_case_of_the_scheme() {
        assert_eq!(
            dsn_keys("a HTTPS://0123456789abcdef0123456789abcdef@host/1 and Http://0123456789abcdef0123456789abcdef@h"),
            "a HTTPS://[redacted]@host/1 and Http://[redacted]@h"
        );
        assert_eq!(
            dsn_keys("ftp://0123456789abcdef0123456789abcdef@host"),
            "ftp://0123456789abcdef0123456789abcdef@host"
        );
        assert_eq!(dsn_keys("ttp://x and ://y"), "ttp://x and ://y");
    }

    #[test]
    fn many_schemes_in_a_long_text_stay_fast() {
        // Before, each `://` lowercased the whole text before it, so this text took many seconds.
        let text = "x://".repeat(100_000);
        let start = std::time::Instant::now();

        assert_eq!(dsn_keys(&text), text);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }
}
