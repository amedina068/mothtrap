//! The parameters of a route. The transaction of an event is often the template
//! of the route, for example `POST /password/reset/{token}`. So it tells the name
//! of each part of the path.

use super::keys;

/// The names of a value that is random but opens nothing: the hash of a file,
/// or the name of a page.
const USUAL_NAMES: [&str; 12] = [
    "hash", "sha", "sha1", "sha256", "md5", "checksum", "digest", "etag", "commit", "revision", "slug", "filename",
];

/// What the route tells about a part of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// The name of the parameter is a secret name.
    Secret,
    /// The name tells that a long random value is not a token.
    Usual,
    /// The route tells nothing.
    Unknown,
}

/// The kind of each part of the path, as `path.split('/')` gives the parts. It
/// is empty when the transaction is not a template of the path. The app can be
/// in a folder of the host, so the template is the end of the path.
pub(super) fn parts(transaction: &str, path: &str, is_secret: impl Fn(&str, &str, &str) -> bool) -> Vec<Part> {
    let Some(start) = transaction.find('/') else {
        return Vec::new();
    };
    // A method can be before the template, for example `GET /a`.
    let (method, template) = transaction.split_at(start);
    if !method.trim_end().bytes().all(|byte| byte.is_ascii_uppercase()) || !template.contains(['{', ':', '<']) {
        return Vec::new();
    }
    let template: Vec<&str> = template.trim_matches('/').split('/').collect();
    let end = path.trim_end_matches('/').len();
    let trimmed: Vec<&str> = path.get(..end).unwrap_or_default().split('/').collect();
    let Some(offset) = trimmed.len().checked_sub(template.len()) else {
        return Vec::new();
    };
    let mut parts = vec![Part::Unknown; path.split('/').count()];
    let mut before = "";
    for ((name, value), part) in template
        .iter()
        .zip(trimmed.iter().skip(offset))
        .zip(parts.iter_mut().skip(offset))
    {
        match parameter(name) {
            Some(name) => {
                *part = if is_secret(name, before, value) {
                    Part::Secret
                } else if USUAL_NAMES.contains(&keys::exact_key(name).as_str()) {
                    Part::Usual
                } else {
                    Part::Unknown
                };
            }
            None if name == value => before = name,
            None => return Vec::new(),
        }
    }
    parts
}

/// The name of a parameter: `{token}`, `{token?}` and `{post:slug}` of Laravel,
/// `{path:path}` of `FastAPI`, `:token` of Express, and `<token>` and `<int:id>` of
/// Django and Flask.
fn parameter(part: &str) -> Option<&str> {
    if let Some(name) = part.strip_prefix('{').and_then(|name| name.strip_suffix('}')) {
        return name.split([':', '?']).next();
    }
    if let Some(name) = part.strip_prefix('<').and_then(|name| name.strip_suffix('>')) {
        return name.rsplit(':').next();
    }
    let name = part.strip_prefix(':')?;
    name.split(['?', '(']).next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrub::keys::Place;

    #[test]
    fn the_template_gives_the_names_of_the_path() {
        use Part::{Secret, Unknown, Usual};
        for (transaction, path, expected) in [
            ("GET /reset/{token}", "/reset/a", vec![Unknown, Unknown, Secret]),
            // The app is in the folder `/shop` of the host.
            (
                "/reset/{token?}/",
                "/shop/reset/a/",
                vec![Unknown, Unknown, Unknown, Secret, Unknown],
            ),
            ("GET /s/{session}", "/s/88", vec![Unknown, Unknown, Unknown]),
            (
                "GET /s/{key}/{token}",
                "/s/a1/88",
                vec![Unknown, Unknown, Secret, Secret],
            ),
            ("GET /f/<str:hash>", "/f/a", vec![Unknown, Unknown, Usual]),
            (
                "GET /f/:slug/:id(\\d+)",
                "/f/a/1",
                vec![Unknown, Unknown, Usual, Unknown],
            ),
            ("GET /reset/{token}", "/other/a", vec![]),
            ("GET /reset/{token}", "/a", vec![]),
            ("GET /reset/a", "/reset/a", vec![]),
            ("App\\Jobs\\Send", "/reset/a", vec![]),
            ("App/Jobs/{a}", "/Jobs/a", vec![]),
        ] {
            assert_eq!(
                parts(transaction, path, |name, before, value| {
                    keys::is_secret_part(name, before, value, keys::rule(name, before, Place::Input))
                }),
                expected,
                "{transaction} {path}"
            );
        }
    }
}
