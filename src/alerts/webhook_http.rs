//! The only network path of the Slack, Discord and generic webhook senders.
//!
//! Each send builds its own client with these rules:
//!
//! - No proxy. A proxy from `HTTP_PROXY` would resolve the host again and skip the pin.
//! - The connection goes only to the addresses that passed the SSRF check: the client's own DNS
//!   answers only the pinned host, so a DNS answer that changes after the check (DNS rebinding)
//!   has no effect.
//! - No redirects. A redirect answer is a failed send.
//! - A 10-second limit for the HTTP request. The DNS check of the send runs before the request
//!   and has a 10-second limit of its own, so a send can take up to 20 seconds.
//! - The client reads at most 64 KiB of the answer and never shows it.
//!
//! Tests swap the service for [`WebhookHttp::fake`], which answers DNS from a table and records
//! each request instead of sending it.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;

use crate::alerts::senders::url::mask;
use crate::alerts::webhook_url::Pin;

/// The time limit of one HTTP request, and of one DNS lookup.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The most bytes of an answer that a send reads.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// One outgoing webhook request. `Debug` masks the URL, because a Slack or Discord URL holds a
/// token.
#[derive(Clone)]
pub struct WebhookRequest {
    pub url: Url,
    pub pin: Option<Pin>,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl fmt::Debug for WebhookRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookRequest")
            .field("url", &mask(self.url.as_str()))
            .field("pin", &self.pin)
            .field("headers", &self.headers)
            .field("body", &self.body)
            .finish()
    }
}

impl WebhookRequest {
    /// The value of a header, by a name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Why a send failed. The text of a failure never holds the answer or an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpFailure {
    /// The destination answered with a status that is not 2xx.
    Status(u16),
    /// No answer in time, or no connection.
    Connection,
}

/// The webhook HTTP client, a service so that tests can swap it.
pub struct WebhookHttp {
    fake: Option<Fake>,
}

#[derive(Default)]
struct Fake {
    dns: Mutex<HashMap<String, Vec<String>>>,
    answer: Mutex<FakeAnswer>,
    sent: Mutex<Vec<WebhookRequest>>,
}

/// The answer of the fake to each request.
#[derive(Debug, Clone)]
pub enum FakeAnswer {
    Status(u16, String),
    ConnectionError,
}

impl Default for FakeAnswer {
    fn default() -> Self {
        Self::Status(200, "ok".to_owned())
    }
}

#[singleton]
async fn webhook_http() -> laravel::Result<WebhookHttp> {
    Ok(WebhookHttp::live())
}

impl WebhookHttp {
    /// The real client.
    pub fn live() -> Self {
        Self { fake: None }
    }

    /// A client that answers each request with `200 ok` and resolves no host. Set the DNS
    /// answers with [`dns`](Self::dns).
    pub fn fake() -> Self {
        Self {
            fake: Some(Fake::default()),
        }
    }

    /// Sets the DNS answer of the fake for one host. A text that is not an address is left out,
    /// as the PHP resolver does.
    pub fn dns(&self, host: &str, addresses: &[&str]) -> &Self {
        let fake = self.expect_fake();
        lock(&fake.dns).insert(
            host.to_owned(),
            addresses.iter().map(|address| (*address).to_owned()).collect(),
        );
        self
    }

    /// Sets the answer of the fake to each request.
    pub fn answer(&self, answer: FakeAnswer) -> &Self {
        *lock(&self.expect_fake().answer) = answer;
        self
    }

    /// The requests that the fake received.
    pub fn sent(&self) -> Vec<WebhookRequest> {
        lock(&self.expect_fake().sent).clone()
    }

    fn expect_fake(&self) -> &Fake {
        self.fake.as_ref().expect("the webhook client is not faked")
    }

    /// The A and AAAA addresses of the host. A failed lookup gives no address.
    pub async fn resolve(&self, host: &str) -> Vec<IpAddr> {
        if let Some(fake) = &self.fake {
            return lock(&fake.dns)
                .get(host)
                .map(|addresses| addresses.iter().filter_map(|address| address.parse().ok()).collect())
                .unwrap_or_default();
        }

        match tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, 0))).await {
            Ok(Ok(addresses)) => addresses.map(|address| address.ip()).collect(),
            _ => Vec::new(),
        }
    }

    /// Posts the JSON body.
    pub async fn post(&self, request: WebhookRequest) -> Result<(), HttpFailure> {
        if let Some(fake) = &self.fake {
            lock(&fake.sent).push(request);

            let answer = lock(&fake.answer).clone();
            return match answer {
                FakeAnswer::Status(status, _) if (200..300).contains(&status) => Ok(()),
                FakeAnswer::Status(status, _) => Err(HttpFailure::Status(status)),
                FakeAnswer::ConnectionError => Err(HttpFailure::Connection),
            };
        }

        send(request).await
    }
}

/// The client of one send. It is public so that a test can send to a local listener.
pub fn client(pin: Option<&Pin>) -> reqwest::Result<reqwest::Client> {
    // Reqwest has no TLS crypto provider of its own in this build. The framework installs one when
    // the application starts.
    reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(TIMEOUT)
        .connect_timeout(TIMEOUT)
        .dns_resolver(Arc::new(PinnedResolver(pin.cloned())))
        .build()
}

/// The only DNS of the client: it answers the pinned host with the checked addresses, and refuses
/// every other name. So the client never asks the system resolver, even when a host string does
/// not match the pin. An IP literal needs no DNS.
struct PinnedResolver(Option<Pin>);

impl Resolve for PinnedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let addresses = self
            .0
            .as_ref()
            .filter(|pin| pin.host.eq_ignore_ascii_case(name.as_str()))
            .map(Pin::socket_addresses);

        Box::pin(async move {
            match addresses {
                Some(addresses) => Ok(Box::new(addresses.into_iter()) as Addrs),
                None => Err("the host is not pinned".into()),
            }
        })
    }
}

async fn send(request: WebhookRequest) -> Result<(), HttpFailure> {
    let client = client(request.pin.as_ref()).map_err(|error| {
        tracing::warn!(error = %safe_cause(error), "The webhook client could not be built.");

        HttpFailure::Connection
    })?;
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

    for (name, value) in &request.headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::try_from(name.as_str()),
            HeaderValue::try_from(value.as_str()),
        ) {
            headers.insert(name, value);
        }
    }

    let mut response = client
        .post(request.url)
        .headers(headers)
        .body(request.body)
        .send()
        .await
        .map_err(|error| {
            let (timeout, connect) = (error.is_timeout(), error.is_connect());
            let cause = safe_cause(error);
            tracing::warn!(timeout, connect, error = %cause, "The webhook send failed.");

            HttpFailure::Connection
        })?;

    let status = response.status();
    let mut read = 0;

    // Read a small part of the answer, so the connection ends cleanly, and drop it.
    while read < MAX_ANSWER_BYTES {
        match response.chunk().await {
            Ok(Some(chunk)) => read += chunk.len(),
            _ => break,
        }
    }

    if status.is_success() {
        Ok(())
    } else {
        Err(HttpFailure::Status(status.as_u16()))
    }
}

/// The text of a client error and of its causes, with no URL: a Slack or Discord URL holds a token.
pub fn safe_cause(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);

    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }

    text
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
