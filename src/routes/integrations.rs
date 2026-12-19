use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::github_webhook;
use crate::http::middleware::throttle_token;
use crate::integrations::github::webhook::MAX_BODY_BYTES;

/// The most webhook requests of one client address in one minute.
pub const GITHUB_WEBHOOK_PER_MINUTE: u32 = 600;

/// The webhooks of the outside services, with no session, no CSRF and no Inertia. Each handler
/// checks the signature of the body. The throttle counts each client address in the memory of the
/// process, so a request writes no rate limit row to the database.
pub fn routes(route: &mut Router) {
    route
        .post("/api/integrations/github/webhook", github_webhook::store)
        .middleware((
            throttle_token(GITHUB_WEBHOOK_PER_MINUTE, "github-webhook"),
            LimitBody::bytes(MAX_BODY_BYTES),
        ));
}
