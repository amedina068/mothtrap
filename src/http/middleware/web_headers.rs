//! The security headers of the web pages.
//!
//! The CSP allows the scripts of the app origin and the inline scripts with the nonce of the
//! request. `vite()` and the inline script of `app.html` use that nonce. The inline styles stay
//! allowed. HSTS goes only on an HTTPS response. A response to a signed-in user is not stored in
//! the browser cache, so Back after log out does not show it.
//!
//! The middleware is in the `web` group only. The API, the health check and the MCP routes get
//! none of these headers. A web route that must not get them can opt out with
//! `.without_middleware::<security_headers>()`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::auth::Auth;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::models::User;
use crate::support::file_cache::FileCache;

pub const HSTS: &str = "max-age=31536000";
pub const NO_STORE: &str = "no-store, private";

/// The dev server of the last `public/hot` that a page read. The file changes only when Vite
/// starts or stops, so a page reads it again only when it changes.
static DEV_SERVER: FileCache<Option<String>> = FileCache::new();

/// Length of the CSP nonce, as the nonce of `Vite::useCspNonce()` in the PHP app.
const NONCE_LENGTH: usize = 40;

/// One more origin for the `form-action` source of the CSP of one response. A handler puts it in
/// the response extensions when its page posts a form to another site, for example the manifest
/// form of the GitHub App.
///
/// The browser reads the CSP only when it loads a document. An Inertia visit keeps the document
/// and its old CSP, and the browser then blocks the form with no message. So the answer to an
/// Inertia visit of such a page is `409` with `X-Inertia-Location`, and the client loads the page
/// as a new document.
#[derive(Debug, Clone)]
pub struct FormActionOrigin(pub String);

/// Whether a user is signed in at the end of the request. `track_signed_in_user` sets it, because
/// the session starts after `security_headers` runs.
#[derive(Clone, Default)]
struct SignedIn(Arc<AtomicBool>);

/// Sets the security headers on each response of the `web` group, error pages included. It runs
/// first in the group.
#[middleware]
pub async fn security_headers(mut request: Request, next: Next) -> Response {
    let nonce = laravel::str::random(NONCE_LENGTH);
    laravel::view::use_csp_nonce(nonce.clone());

    let secure = request.is_secure();
    let signed_in = SignedIn::default();
    request.extensions_mut().insert(signed_in.clone());

    let config = laravel::config();
    let public = config.app.base_path.join("public");
    let dev_server = DEV_SERVER.get(&public.join("hot"), || dev_server(&public));
    let app = app_origin(&config.app.url);
    let inertia_visit = request
        .header("x-inertia")
        .is_some()
        .then(|| request.uri().path_and_query().map(ToString::to_string))
        .flatten();

    let response = next.run(request).await;
    let form_action = response
        .extensions()
        .get::<FormActionOrigin>()
        .and_then(|origin| origin_of(&origin.0));
    let policy = policy(&nonce, app.as_deref(), dev_server.as_deref(), form_action.as_deref());

    let response = match inertia_visit {
        Some(path) if form_action.is_some() => load_document(response, &path),
        _ => response,
    };
    let mut response = response.with_headers([
        ("x-frame-options", "DENY"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        ("content-security-policy", policy.as_str()),
    ]);

    if secure {
        response = response.with_header("strict-transport-security", HSTS);
    }

    if signed_in.0.load(Ordering::Relaxed) {
        response = response.with_header("cache-control", NO_STORE);
    }

    response
}

/// Changes the answer of an Inertia visit into a visit that loads a new document. The cookies of
/// the answer stay.
fn load_document(mut response: Response, path: &str) -> Response {
    *response.status_mut() = StatusCode::CONFLICT;
    *response.body_mut() = axum::body::Body::empty();
    for name in ["content-length", "content-type", "x-inertia"] {
        response.headers_mut().remove(name);
    }

    response.with_header("x-inertia-location", path)
}

/// Notes for `security_headers` whether a user is signed in when the handler is done. It runs after
/// the session starts. It reads the user after the handler, so a login or a logout counts.
#[middleware]
pub async fn track_signed_in_user(auth: Auth<User>, request: Request, next: Next) -> Response {
    let signed_in = request.extension::<SignedIn>().cloned();

    let response = next.run(request).await;

    if let Some(signed_in) = signed_in {
        // If the user cannot be read, keep the page out of the cache.
        signed_in.0.store(auth.check().await.unwrap_or(true), Ordering::Relaxed);
    }

    response
}

/// The CSP of the PHP app, with one more origin in `form-action` when a page posts a form to
/// another site. The code removes the empty and the repeated sources.
pub fn policy(nonce: &str, app: Option<&str>, dev: Option<&str>, form: Option<&str>) -> String {
    let nonce = format!("'nonce-{nonce}'");
    let dev_socket = dev.map(|dev| dev.replacen("http", "ws", 1));
    let (app, dev, dev_socket, form) = (
        app.unwrap_or_default(),
        dev.unwrap_or_default(),
        dev_socket.unwrap_or_default(),
        form.unwrap_or_default(),
    );

    let directives: [(&str, Vec<&str>); 10] = [
        ("default-src", vec!["'self'"]),
        ("script-src", vec!["'self'", &nonce, app, dev]),
        ("style-src", vec!["'self'", "'unsafe-inline'", app, dev]),
        ("img-src", vec!["'self'", "data:", "blob:", app, dev]),
        ("font-src", vec!["'self'", "data:", app, dev]),
        ("connect-src", vec!["'self'", app, dev, &dev_socket]),
        ("object-src", vec!["'none'"]),
        ("base-uri", vec!["'self'"]),
        ("form-action", vec!["'self'", app, form]),
        ("frame-ancestors", vec!["'none'"]),
    ];

    directives
        .iter()
        .map(|(name, sources)| {
            let mut unique: Vec<&str> = Vec::new();
            for source in sources.iter().filter(|source| !source.is_empty()) {
                if !unique.contains(source) {
                    unique.push(source);
                }
            }
            format!("{name} {}", unique.join(" "))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The origin of `APP_URL` (scheme, host and port). The asset URLs use it, and a visitor can open
/// the app on another trusted host name.
pub fn app_origin(app_url: &str) -> Option<String> {
    origin_of(app_url)
}

/// The origin of the Vite dev server (`npm run dev`) from `public/hot`, or `None` for the built
/// assets.
pub fn dev_server(public: &Path) -> Option<String> {
    let url = std::fs::read_to_string(public.join("hot")).ok()?;

    origin_of(url.trim())
}

/// `scheme://authority` of an `http` or `https` URL.
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }

    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return None;
    }

    Some(format!("{scheme}://{authority}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_is_the_policy_of_the_php_app() {
        assert_eq!(
            policy("abc", Some("http://localhost:8000"), None, None),
            "default-src 'self'; script-src 'self' 'nonce-abc' http://localhost:8000; \
             style-src 'self' 'unsafe-inline' http://localhost:8000; \
             img-src 'self' data: blob: http://localhost:8000; font-src 'self' data: http://localhost:8000; \
             connect-src 'self' http://localhost:8000; object-src 'none'; base-uri 'self'; \
             form-action 'self' http://localhost:8000; frame-ancestors 'none'"
        );
    }

    #[test]
    fn the_dev_server_and_its_socket_join_the_policy() {
        let policy = policy("abc", Some("http://localhost:8000"), Some("http://[::1]:5173"), None);

        assert!(policy.contains("script-src 'self' 'nonce-abc' http://localhost:8000 http://[::1]:5173;"));
        assert!(policy.contains("connect-src 'self' http://localhost:8000 http://[::1]:5173 ws://[::1]:5173;"));
        assert!(policy.contains("form-action 'self' http://localhost:8000;"));
    }

    #[test]
    fn the_policy_drops_a_missing_origin() {
        assert!(
            policy("abc", None, None, Some("https://github.com")).contains("form-action 'self' https://github.com; ")
        );
        assert!(policy("abc", None, None, None).starts_with("default-src 'self'; script-src 'self' 'nonce-abc'; "));
    }

    #[test]
    fn the_dev_server_comes_from_the_hot_file() {
        let public = std::env::temp_dir().join(format!("mothtrap-hot-{}", std::process::id()));
        std::fs::create_dir_all(&public).unwrap();

        assert_eq!(dev_server(&public), None);

        std::fs::write(public.join("hot"), "http://[::1]:5173/some/path\n").unwrap();
        assert_eq!(dev_server(&public).as_deref(), Some("http://[::1]:5173"));

        std::fs::write(public.join("hot"), "not a url").unwrap();
        assert_eq!(dev_server(&public), None);

        std::fs::remove_dir_all(&public).unwrap();
    }

    #[test]
    fn the_app_origin_keeps_the_port_and_drops_the_path() {
        assert_eq!(
            app_origin("https://errors.example.com:8443/x").as_deref(),
            Some("https://errors.example.com:8443")
        );
        assert_eq!(app_origin("errors.example.com"), None);
    }
}
