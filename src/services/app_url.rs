//! Absolute URLs on `APP_URL`, as `UseAppUrl` in the PHP app.
//!
//! During a request, the framework URL helpers (`laravel::url::route`, `laravel::url::to`, signed
//! URLs and the password reset link) use the origin of the request: its `Host` header, or the
//! `X-Forwarded-*` headers of a trusted proxy. The framework has no setting to force `APP_URL`.
//! A link that leaves the app, for example in an email, must use these helpers. Then a forged host
//! or a proxy header cannot change the link.

/// `APP_URL` without the trailing slash.
pub fn root() -> String {
    laravel::config().app.url.trim_end_matches('/').to_owned()
}

/// `path` on `APP_URL`. A full URL keeps its path, its query and its fragment, and gets the origin
/// of `APP_URL`. Use it on a URL of `laravel::url::route`.
pub fn to(path_or_url: &str) -> String {
    on_root(&root(), path_or_url)
}

/// The link of an invitation: `/invitations/{token}` on `APP_URL`. The token is URL-safe.
pub fn invitation(token: &str) -> String {
    to(&format!("/invitations/{token}"))
}

fn on_root(root: &str, path_or_url: &str) -> String {
    let path = match path_or_url.split_once("://") {
        Some((_, rest)) => rest.find(['/', '?', '#']).map_or("", |start| &rest[start..]),
        None => path_or_url,
    };

    match path.chars().next() {
        Some('/') => format!("{root}{path}"),
        _ => format!("{root}/{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_url_gets_the_origin_of_app_url() {
        let root = "http://localhost:8080";

        assert_eq!(
            on_root(root, "https://127.0.0.1:8443/invitations/abc?email=a%40b.c#top"),
            "http://localhost:8080/invitations/abc?email=a%40b.c#top"
        );
        assert_eq!(on_root(root, "http://evil.example.com"), "http://localhost:8080/");
        assert_eq!(
            on_root(root, "http://evil.example.com?x=1"),
            "http://localhost:8080/?x=1"
        );
    }

    #[test]
    fn a_path_goes_on_app_url() {
        let root = "https://errors.example.com";

        assert_eq!(on_root(root, "/login"), "https://errors.example.com/login");
        assert_eq!(on_root(root, "login"), "https://errors.example.com/login");
        assert_eq!(on_root(root, ""), "https://errors.example.com/");
    }
}
