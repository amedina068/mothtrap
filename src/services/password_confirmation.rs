//! The password confirmation: some pages and actions need the password again, at most
//! `AUTH_PASSWORD_TIMEOUT` seconds (3 hours) before the request.
//!
//! The session keeps the time of the last confirmation under `auth.password_confirmed_at`, as
//! Unix seconds, the same key as Laravel PHP. The intended URL is kept only as a relative path
//! that starts with one `/`, so the redirect after the confirmation never leaves the app.

use laravel::prelude::*;

use crate::config::account::Account;

pub const CONFIRMED_AT: &str = "auth.password_confirmed_at";

/// The time after a confirmation in which the user can delete the account or change the email
/// with no password.
const FRESH_SECONDS: u64 = 5 * 60;

/// The session key that `Redirect::intended` reads.
pub const INTENDED: &str = "url.intended";

/// The session key of an action (not a `GET`) that waits for the confirmation. The confirmation does
/// not run it, because its body is not kept: it can hold a secret.
const INTERRUPTED: &str = "auth.password_interrupted";

/// Whether an action waits for the confirmation, so the person must click its button again.
pub fn interrupted_an_action(session: &Session) -> bool {
    session.get::<bool>(INTERRUPTED).unwrap_or(false)
}

/// Records a confirmation now.
pub fn confirm(session: &Session) {
    session.forget(INTERRUPTED);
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

/// Keeps the intended URL: the path and the query of a `GET`, or the page that sent a form, as
/// `Redirect::guest` in Laravel PHP. A form URL itself cannot take a `GET`.
pub fn remember_intended(session: &Session, request: &Request) {
    let is_page = request.method() == laravel::http::Method::GET;
    session.put(INTERRUPTED, !is_page);

    let intended = if is_page {
        request.uri().path_and_query().map(|path| path.as_str().to_owned())
    } else {
        previous_path(request)
    };

    if let Some(path) = intended.as_deref().and_then(safe_path) {
        session.put(INTENDED, path);
    }
}

/// The page that sent the request, from the `Referer`, as a path. A URL of another origin stays
/// absolute, so `safe_path` refuses it and the header cannot send the user to another site.
fn previous_path(request: &Request) -> Option<String> {
    let referer = request.header("referer")?;
    let origin = request.origin();
    let path = referer.strip_prefix(origin.trim_end_matches('/')).unwrap_or(referer);

    Some(path.to_owned())
}

/// Takes the intended URL from the session as a safe relative path. An absolute URL of the
/// request origin becomes its path. Any other value is dropped.
pub fn pull_intended(session: &Session, origin: &str) -> Option<String> {
    let intended = session.pull::<String>(INTENDED)?;
    let path = intended.strip_prefix(origin.trim_end_matches('/')).unwrap_or(&intended);

    safe_path(path).map(str::to_owned)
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
    use super::safe_path;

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
