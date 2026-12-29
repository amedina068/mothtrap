//! The password confirmation: some pages and actions need the password again, at most
//! `AUTH_PASSWORD_TIMEOUT` seconds (3 hours) before the request.
//!
//! The session keeps the time of the last confirmation under `auth.password_confirmed_at`, as
//! Unix seconds, the same key as Laravel PHP.
//!
//! The page to open after the confirmation is in the URL of the confirmation page, and not in the
//! session. The framework saves the complete session at the end of each request, so a parallel
//! request of the last page can remove a value. The page is always a relative path that starts with
//! one `/`, so the redirect after the confirmation never leaves the app.

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::config::account::Account;

pub const CONFIRMED_AT: &str = "auth.password_confirmed_at";

/// The time after a confirmation in which the user can delete the account or change the email
/// with no password.
const FRESH_SECONDS: u64 = 5 * 60;

/// The session key of the page that a guest wanted to open. `Redirect::intended` reads it.
pub const INTENDED: &str = "url.intended";

const PAGE: &str = "/user/confirm-password";

/// The page or the action that waits for the confirmation. The query of the confirmation page and
/// its forms carry the two values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// The page to open after the confirmation.
    pub return_to: Option<String>,
    /// An action (not a `GET`) waits, so the person must click its button again. The confirmation
    /// does not run it, because its body is not kept: it can hold a secret.
    pub interrupted: bool,
}

impl Waiting {
    /// The values of a query or a form. An unsafe page is dropped.
    pub fn new(return_to: Option<&str>, interrupted: Option<&str>, origin: &str) -> Self {
        Self {
            return_to: return_to.and_then(|page| local_path(page, origin)).map(str::to_owned),
            interrupted: interrupted == Some("1"),
        }
    }

    /// The path and the query of a `GET`, or the page that sent a form, as `Redirect::guest` in
    /// Laravel PHP. A form URL itself cannot take a `GET`.
    pub fn of(request: &Request) -> Self {
        let is_page = request.method() == laravel::http::Method::GET;
        let page = if is_page {
            request.uri().path_and_query().map(ToString::to_string)
        } else {
            request.header("referer").map(str::to_owned)
        };

        Self {
            return_to: page
                .as_deref()
                .and_then(|page| local_path(page, &request.origin()))
                .map(str::to_owned),
            interrupted: !is_page,
        }
    }

    /// The URL of the confirmation page.
    pub fn url(&self) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());

        if let Some(page) = &self.return_to {
            query.append_pair("return", page);
        }
        if self.interrupted {
            query.append_pair("interrupted", "1");
        }

        let query = query.finish();

        if query.is_empty() {
            PAGE.to_owned()
        } else {
            format!("{PAGE}?{query}")
        }
    }

    pub fn page(&self) -> &str {
        self.return_to.as_deref().unwrap_or("/dashboard")
    }
}

/// Records a confirmation now.
pub fn confirm(session: &Session) {
    session.put(CONFIRMED_AT, laravel::now().timestamp().as_second());
}

/// Ends the confirmation, for example after a login.
pub fn forget(session: &Session) {
    session.forget(CONFIRMED_AT);
}

/// Whether the last confirmation is recent enough. A time in the future does not count, so a
/// clock that moves back cannot extend a confirmation.
pub fn is_recent(session: &Session) -> bool {
    let timeout = laravel::config().section::<Account>().password_timeout.as_secs();

    is_newer_than(session, timeout)
}

/// Whether the last confirmation can replace the password in a form that asks for it each time.
pub fn is_fresh(session: &Session) -> bool {
    is_newer_than(session, FRESH_SECONDS)
}

fn is_newer_than(session: &Session, seconds: u64) -> bool {
    let Some(confirmed_at) = session.get::<i64>(CONFIRMED_AT) else {
        return false;
    };
    let age = laravel::now().timestamp().as_second() - confirmed_at;

    u64::try_from(age).is_ok_and(|age| age < seconds)
}

/// Takes the intended URL from the session as a safe relative path. An absolute URL of the
/// request origin becomes its path. Any other value is dropped.
pub fn pull_intended(session: &Session, origin: &str) -> Option<String> {
    let intended = session.pull::<String>(INTENDED)?;

    local_path(&intended, origin).map(str::to_owned)
}

/// The path of a URL of this origin. A URL of another origin stays absolute, so `safe_path`
/// refuses it.
fn local_path<'a>(url: &'a str, origin: &str) -> Option<&'a str> {
    safe_path(url.strip_prefix(origin.trim_end_matches('/')).unwrap_or(url))
}

/// The path when it is a relative path that starts with exactly one `/` and has no backslash.
/// `//host`, `/\host` and `https://host` are refused.
pub fn safe_path(path: &str) -> Option<&str> {
    let relative = path.starts_with('/') && !path.starts_with("//");
    let clean = !path.contains('\\') && !path.chars().any(char::is_control);

    (relative && clean).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::{Waiting, safe_path};

    const ORIGIN: &str = "https://errors.example.com";

    #[test]
    fn the_url_of_the_page_carries_only_a_safe_page() {
        let url = |page: Option<&str>, interrupted: Option<&str>| Waiting::new(page, interrupted, ORIGIN).url();

        assert_eq!(url(None, None), "/user/confirm-password");
        assert_eq!(
            url(Some("/device?code=A&x=1"), Some("1")),
            "/user/confirm-password?return=%2Fdevice%3Fcode%3DA%26x%3D1&interrupted=1"
        );
        assert_eq!(
            url(Some("https://errors.example.com/projects"), Some("0")),
            "/user/confirm-password?return=%2Fprojects"
        );
        for page in [
            "https://evil.test/a",
            "//evil.test",
            "https://errors.example.com.evil.test/a",
            "https://errors.example.com//evil.test",
            "https://errors.example.com@evil.test/",
        ] {
            assert_eq!(url(Some(page), None), "/user/confirm-password", "{page}");
        }
    }

    #[test]
    fn only_a_local_path_is_safe() {
        assert_eq!(safe_path("/settings/security?x=1"), Some("/settings/security?x=1"));
        assert_eq!(safe_path("//evil.test/a"), None);
        assert_eq!(safe_path("/\\evil.test"), None);
        assert_eq!(safe_path("https://evil.test"), None);
        assert_eq!(safe_path("evil"), None);
        assert_eq!(safe_path("/a\nb"), None);
    }
}
