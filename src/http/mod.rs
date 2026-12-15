pub mod error_pages;
pub mod handlers;
pub mod middleware;

use serde_json::json;

/// Flashes a success toast for the next page, as `Inertia::flash('toast', ...)` in the PHP app.
/// The React layout shows `flash.toast` with sonner.
pub fn toast_success(message: impl Into<String>) -> laravel::Result<()> {
    laravel::inertia::flash("toast", json!({ "type": "success", "message": message.into() }))
}
