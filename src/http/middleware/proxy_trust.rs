//! Records the requests of a proxy on a private address that the app does not trust, for
//! `doctor`. The state is the `ProxyTrust` service.

use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::services::proxy_trust::{ProxyTrust, untrusted_sender};

/// Records the private address of a proxy that the app does not trust. A cache error does not change
/// the answer.
#[middleware]
pub async fn record_untrusted_forward(
    trust: Inject<ProxyTrust>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if let Some(peer) = untrusted_sender(&request) {
        trust.record(peer, laravel::now().timestamp().as_second()).await;
    }

    Ok(next.run(request).await)
}
