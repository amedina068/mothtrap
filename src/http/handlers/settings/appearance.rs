use laravel::inertia::{self, Page};

/// `GET /settings/appearance`. The theme lives in the browser (local storage and the plain
/// `appearance` cookie), so the page has no props.
pub async fn edit() -> Page {
    inertia::render("settings/Appearance", ())
}
