//! The requests to the identity provider. Each one has a time limit and a size limit, and follows
//! no redirect, because a redirect can leave `https` and take the client secret with it.

use std::time::Duration;

use laravel::http::client::{Client, PendingRequest};
use laravel::stream::TryStreamExt;

use super::one_line;

const MAX_BYTES: usize = 256 * 1024;

/// An answer of the provider with any status.
pub struct Answer {
    pub status: u16,
    /// `None` when the body is too large.
    pub body: Option<Vec<u8>>,
}

/// The provider did not answer. The text is safe to show to the operator and to log.
pub struct Unreachable(pub String);

pub fn client() -> Client {
    Client::new().configure_transport(|transport| {
        transport
            .redirect(reqwest::redirect::Policy::none())
            // A second request with the same code can end the session at the provider.
            .retry(reqwest::retry::never())
    })
}

/// Sends the request. `timeout` is the time for the full answer.
pub async fn send(request: PendingRequest, timeout: Duration) -> Result<Answer, Unreachable> {
    tokio::time::timeout(timeout, read(request.accept_json().timeout(timeout)))
        .await
        .map_err(|_| Unreachable(format!("no answer in {} seconds.", timeout.as_secs())))?
        .map_err(|error| Unreachable(one_line(&error.to_string())))
}

async fn read(request: PendingRequest) -> Result<Answer, laravel::http::client::Error> {
    let response = request.stream().await?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    let mut chunks = response.chunks();

    while let Some(chunk) = chunks.try_next().await? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Ok(Answer { status, body: None });
        }

        body.extend_from_slice(&chunk);
    }

    Ok(Answer {
        status,
        body: Some(body),
    })
}
