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

/// Flashes an error toast for the next page.
pub fn toast_error(message: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash("toast", json!({ "type": "error", "message": message.into() }))
}
