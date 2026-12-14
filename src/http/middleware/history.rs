use laravel::http::{Next, middleware};
use laravel::inertia;
use laravel::prelude::*;

/// Encrypts the browser history when the browser can do it, so Back after log out cannot show the
/// props of a signed-in page. It runs after the Inertia middleware: `HandleInertiaRequests::share`
/// runs before the request has its Inertia state, so it cannot set this.
#[middleware]
pub async fn encrypt_history(request: Request, next: Next) -> laravel::Result<Response> {
    inertia::encrypt_history(is_secure_context(&request))?;

    Ok(next.run(request).await)
}

/// The browser has `crypto.subtle` only in a secure context: HTTPS, or localhost over HTTP. A plain
/// HTTP address on the LAN has none.
fn is_secure_context(request: &Request) -> bool {
    let host = request.host();
    let host = strip_port(&host);

    request.is_secure() || matches!(host, "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost")
}

/// The host without its port: `localhost:8000` is `localhost`, and `[::1]:8000` is `[::1]`.
fn strip_port(host: &str) -> &str {
    match host.rfind(':') {
        Some(colon) if !host[colon..].contains(']') => &host[..colon],
        _ => host,
    }
}
