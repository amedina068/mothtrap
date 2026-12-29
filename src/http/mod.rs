pub mod access;
pub mod error_pages;
pub mod handlers;
pub mod middleware;

use serde_json::json;

/// Flashes a success toast for the next page.
/// The React layout shows `flash.toast` with sonner.
pub fn toast_success(message: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash("toast", json!({ "type": "success", "message": message.into() }))
}

/// Flashes a toast that is not a result, for the next page.
pub fn toast_info(message: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash("toast", json!({ "type": "info", "message": message.into() }))
}

/// Flashes a notice for the GitHub section of the Integrations page: why a step on GitHub did not
/// finish, and what to do. The page shows it as a banner, because a toast closes before the user
/// reads the steps. `variant` is a variant of the banner: `info` or `destructive`.
fn github_notice(variant: &str, title: &str, detail: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash(
        "github_notice",
        json!({ "variant": variant, "title": title, "detail": detail.into() }),
    )
}

/// Flashes an error toast for the next page.
pub fn toast_error(message: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash("toast", json!({ "type": "error", "message": message.into() }))
}

/// The most characters of a key that goes into an HTTP header.
const MAX_HEADER_SECRET_CHARS: usize = 200;

/// The text of a form is not a key that an HTTP header can hold.
struct BadHeaderSecret;

/// The trimmed key of a tracker, or `None` for an empty text. A key must be one line of printable
/// ASCII, because it goes into an HTTP header.
fn header_secret(text: Option<&str>) -> Result<Option<String>, BadHeaderSecret> {
    let key = text.map(str::trim).unwrap_or_default();

    if key.is_empty() {
        return Ok(None);
    }

    if key.len() > MAX_HEADER_SECRET_CHARS || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(BadHeaderSecret);
    }

    Ok(Some(key.to_owned()))
}
