use laravel::http::{Next, middleware};
use laravel::prelude::*;

/// Shares the `appearance` cookie (`light`, `dark` or `system`) with the root view, so the first
/// paint has the right theme. `EncryptCookies` skips this cookie, because the frontend writes it.
#[middleware]
pub async fn share_appearance(request: Request, next: Next) -> Response {
    let appearance = request.cookie("appearance").unwrap_or_else(|| "system".to_owned());

    laravel::view::share("appearance", appearance);

    next.run(request).await
}
