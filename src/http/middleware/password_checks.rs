use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::models::User;
use crate::services::password_checks;

/// Counts a password check before the handler reads the form, because the rule `current_password`
/// checks the password at that time. `field` is the password field of the form.
#[middleware]
pub async fn limit_password_checks(request: Request, next: Next, field: &'static str) -> laravel::Result<Response> {
    if let Some(user) = request.user::<User>().await? {
        password_checks::count(&user, field).await?;
    }

    Ok(next.run(request).await)
}
