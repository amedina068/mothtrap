use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::github_webhook;
use crate::integrations::github::webhook::MAX_BODY_BYTES;

/// The webhooks of the outside services, with no session, no CSRF and no Inertia. Each handler
/// checks the signature of the body.
pub fn routes(route: &mut Router) {
    route
        .post("/api/integrations/github/webhook", github_webhook::store)
        .middleware(LimitBody::bytes(MAX_BODY_BYTES));
}
