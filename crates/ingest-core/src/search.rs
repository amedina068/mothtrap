//! The values of an event that the issue search finds: the user of the app and the path of the
//! request. The ingest stores them, and the search reads the words of a person with the same rules.

/// The most characters of a value, as the column `issue_terms.value` holds.
pub const MAX_VALUE: usize = 200;

/// The mark of a value that the PII rules removed, in lower case.
const FILTERED: &str = "[filtered]";

/// The least characters of a hex text that is an id.
const HEX_ID: usize = 16;

/// The users that a search finds for one event.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserValues {
    /// The value that `users_seen` counts: the id, else the username, else the email.
    pub key: Option<String>,
    /// The other values, with no repeat of `key`.
    pub others: Vec<String>,
}

impl UserValues {
    /// The id stays as the app sent it. The username and the email are in lower case. A value that the
    /// PII rules removed, or a part of it, is not a value.
    pub fn new(id: Option<&str>, username: Option<&str>, email: Option<&str>) -> Self {
        let mut values = Self::default();

        for value in [
            id.and_then(|id| term(id.to_owned())),
            username.and_then(|name| term(name.to_lowercase())),
            email.and_then(|email| term(email.to_lowercase())),
        ]
        .into_iter()
        .flatten()
        {
            match &values.key {
                None => values.key = Some(value),
                Some(key) if *key != value && !values.others.contains(&value) => values.others.push(value),
                Some(_) => {}
            }
        }

        values
    }
}

/// The value with no spaces around it, cut to the column, or `None` for no value.
fn term(value: String) -> Option<String> {
    let value = value.trim();

    if value.is_empty() || value.to_lowercase().contains(FILTERED) {
        return None;
    }

    Some(value.chars().take(MAX_VALUE).collect())
}

/// The path of a URL, as the search stores it: no scheme, host, query or fragment, in lower case, and
/// each segment that is a number, a UUID or a long hex text as `{id}`.
///
/// The text of a search has the same rules, so a person can paste a full URL. A text with no scheme is
/// a path, with or without its first `/`.
pub fn path(url: &str) -> Option<String> {
    let url = url.trim();
    let url = url.split(['?', '#']).next().unwrap_or_default();

    if url.is_empty() {
        return None;
    }

    let path = match url.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |slash| &rest[slash..]),
        None => url,
    };
    let mut normal = String::with_capacity(path.len().min(MAX_VALUE * 4) + 1);

    for segment in path.strip_prefix('/').unwrap_or(path).split('/') {
        normal.push('/');

        if is_id(segment) {
            normal.push_str("{id}");
        } else {
            normal.extend(segment.chars().take(MAX_VALUE).flat_map(char::to_lowercase));
        }

        // The column holds no more, so the rest of a long path does not count.
        if normal.len() > MAX_VALUE * 4 {
            break;
        }
    }

    Some(normal.chars().take(MAX_VALUE).collect())
}

/// True for a number, a UUID, or a hex text of at least 16 characters with a digit.
fn is_id(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }

    if segment.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }

    let uuid = segment.len() == 36
        && segment.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });

    uuid || (segment.len() >= HEX_ID
        && segment.bytes().all(|byte| byte.is_ascii_hexdigit())
        && segment.bytes().any(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_gives_its_path_with_no_ids() {
        for (url, expected) in [
            ("https://shop.example.com/Checkout?token=a#top", "/checkout"),
            ("https://shop.example.com", "/"),
            ("https://shop.example.com/", "/"),
            ("/orders/5531/items", "/orders/{id}/items"),
            ("orders/5531", "/orders/{id}"),
            ("/u/0f8fad5b-d9cb-469f-a165-70867728950e", "/u/{id}"),
            ("/files/9a1b2c3d4e5f60718293a4b5", "/files/{id}"),
            // A word of hex letters is not an id, and a short hex text is not one.
            ("/deadbeefdeadbeef/cafe12", "/deadbeefdeadbeef/cafe12"),
            ("/a//b", "/a//b"),
            ("http://[::1]:8000/a/1?b=2", "/a/{id}"),
        ] {
            assert_eq!(path(url).as_deref(), Some(expected), "{url}");
        }

        for url in ["", "  ", "?a=1", "#x"] {
            assert_eq!(path(url), None, "{url}");
        }

        let long = path(&format!("https://a.test/{}", "é".repeat(1000))).expect("a path");
        assert_eq!(long.chars().count(), MAX_VALUE);
    }

    #[test]
    fn the_key_of_a_user_is_the_id_then_the_username_then_the_email() {
        let all = UserValues::new(Some("AbC"), Some("Ana"), Some("Ana@Example.com"));
        assert_eq!(all.key.as_deref(), Some("AbC"));
        assert_eq!(all.others, vec!["ana".to_owned(), "ana@example.com".to_owned()]);

        let named = UserValues::new(None, Some(" Ana "), Some("ana@example.com"));
        assert_eq!(named.key.as_deref(), Some("ana"));

        let email = UserValues::new(Some(""), None, Some("ana@example.com"));
        assert_eq!(email.key.as_deref(), Some("ana@example.com"));
        assert!(email.others.is_empty());

        // The same text as id and username is one value.
        let same = UserValues::new(Some("ana"), Some("Ana"), None);
        assert_eq!((same.key.as_deref(), same.others.len()), (Some("ana"), 0));

        let hidden = UserValues::new(Some("7"), Some("[Filtered]"), Some("[Filtered]@example.com"));
        assert_eq!((hidden.key.as_deref(), hidden.others.len()), (Some("7"), 0));
        assert_eq!(UserValues::new(None, None, Some("[Filtered]")), UserValues::default());
    }
}
