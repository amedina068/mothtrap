//! The only network path of the chat senders, the PagerDuty sender and the generic webhook sender.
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
//! - The client reads at most 64 KiB of the answer and never shows it. A failed send gives the
//!   answer to the sender, which reads only known fields of it (see [`FailedPost`]).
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
use tokio::sync::Notify;

use crate::alerts::senders::url::mask;
use crate::alerts::webhook_url::Pin;

/// The time limit of one HTTP request, and of one DNS lookup.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The most bytes of an answer that a send reads.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// One outgoing webhook request. `Debug` masks the URL, because a Slack or Discord URL holds a
/// token. It shows only the length of the body, because a PagerDuty body holds the integration key.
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
            .field("body_bytes", &self.body.len())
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

/// A failed send and the start of the answer. A sender can read known fields of `answer`, for
/// example `parameters.retry_after` of the Telegram Bot API. `answer` never goes to a log, a page
/// or a stored error, so `Debug` shows only its length.
#[derive(Clone, PartialEq, Eq)]
pub struct FailedPost {
    pub failure: HttpFailure,
    /// At most [`MAX_ANSWER_BYTES`] of the body, as UTF-8 with lossy decoding. Empty for a
    /// connection failure.
    pub answer: String,
}

impl fmt::Debug for FailedPost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FailedPost")
            .field("failure", &self.failure)
            .field("answer_bytes", &self.answer.len())
            .finish()
    }
}

impl FailedPost {
    fn connection() -> Self {
        Self {
            failure: HttpFailure::Connection,
            answer: String::new(),
        }
    }
}

/// The webhook HTTP client, a service so that tests can swap it.
pub struct WebhookHttp {
    fake: Option<Fake>,
}

#[derive(Default)]
struct Fake {
    dns: Mutex<HashMap<String, Vec<String>>>,
    answer: Mutex<FakeAnswer>,
    host_answers: Mutex<HashMap<String, FakeAnswer>>,
    sent: Mutex<Vec<WebhookRequest>>,
}

/// The answer of the fake to each request.
#[derive(Debug, Clone)]
pub enum FakeAnswer {
    Status(u16, String),
    ConnectionError,
    /// `202` after the test calls `notify_one`, for a change while a request is on its way.
    AcceptedAfter(Arc<Notify>),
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

    /// Sets the answer of the fake to each request to one host.
    pub fn answer_from(&self, host: &str, answer: FakeAnswer) -> &Self {
        lock(&self.expect_fake().host_answers).insert(host.to_owned(), answer);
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
        self.post_with_answer(request).await.map_err(|failed| failed.failure)
    }

    /// Posts the JSON body. A failure keeps the start of the answer for the sender.
    pub async fn post_with_answer(&self, request: WebhookRequest) -> Result<(), FailedPost> {
        if let Some(fake) = &self.fake {
            let host_answer = request
                .url
                .host_str()
                .and_then(|host| lock(&fake.host_answers).get(host).cloned());
            let answer = host_answer.unwrap_or_else(|| lock(&fake.answer).clone());
            lock(&fake.sent).push(request);

            return match answer {
                FakeAnswer::Status(status, _) if (200..300).contains(&status) => Ok(()),
                FakeAnswer::Status(status, answer) => Err(FailedPost {
                    failure: HttpFailure::Status(status),
                    answer,
                }),
                FakeAnswer::ConnectionError => Err(FailedPost::connection()),
                FakeAnswer::AcceptedAfter(notify) => {
                    notify.notified().await;

                    Ok(())
                }
            };
        }

        send(request).await
    }
}

/// The client of one send. It is public so that a test can send to a local listener.
pub fn client(pin: Option<&Pin>) -> reqwest::Result<reqwest::Client> {
    // Reqwest has no TLS crypto provider of its own in this build. The framework installs one when
    // the application starts. The framework also turns on HTTP/2 for each reqwest client of the
    // build. One client sends one request, so HTTP/2 gives nothing here.
    reqwest::Client::builder()
        .http1_only()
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

async fn send(request: WebhookRequest) -> Result<(), FailedPost> {
    let client = client(request.pin.as_ref()).map_err(|error| {
        tracing::warn!(error = %safe_cause(error), "The webhook client could not be built.");

        FailedPost::connection()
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

            FailedPost::connection()
        })?;

    let status = response.status();
    let mut answer = Vec::new();

    // Read a small part of the answer, so the connection ends cleanly. Only a failure keeps it.
    while answer.len() < MAX_ANSWER_BYTES {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let room = MAX_ANSWER_BYTES - answer.len();
                answer.extend_from_slice(&chunk[..chunk.len().min(room)]);
            }
            _ => break,
        }
    }

    if status.is_success() {
        Ok(())
    } else {
        Err(FailedPost {
            failure: HttpFailure::Status(status.as_u16()),
            answer: String::from_utf8_lossy(&answer).into_owned(),
        })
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
