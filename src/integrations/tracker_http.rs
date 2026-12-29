//! The only network path of the calls to the ticket trackers that an organization connects with a
//! key: Linear, Shortcut and Jira. It is a service, so tests swap it for [`TrackerHttp::fake`], which
//! answers each operation from a table. No test calls a real tracker.
//!
//! The live client is the client of the alert webhooks (`alerts::webhook_http::client`): no
//! proxy, no redirect, a 10-second limit and the connection pinned to the public addresses of the
//! host. It reads at most 2 MiB of an answer.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use laravel::container::singleton;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Url};
use serde_json::Value;

use crate::alerts::webhook_http::{TIMEOUT, client, safe_cause};
use crate::alerts::webhook_url::{Pin, is_blocked};

/// The most bytes of an answer that a call reads.
pub const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;

/// One request to a tracker. `Debug` hides the headers and the body, because a header holds the key.
#[derive(Clone)]
pub struct TrackerRequest {
    /// The name of the call for the log and the fake, for example `CreateStory`. For Linear, it is
    /// the `operationName` of the GraphQL body.
    pub operation: &'static str,
    pub method: Method,
    pub url: Url,
    pub headers: Vec<(&'static str, String)>,
    /// The JSON body. A `GET` has none.
    pub body: Option<Value>,
}

impl fmt::Debug for TrackerRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrackerRequest")
            .field("operation", &self.operation)
            .field("method", &self.method)
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

impl TrackerRequest {
    /// The value of a header, by a name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The JSON body, or `Null`.
    pub fn json(&self) -> &Value {
        self.body.as_ref().unwrap_or(&Value::Null)
    }
}

/// The answer of a tracker. `Debug` shows only the length of the body.
#[derive(Clone, PartialEq, Eq)]
pub struct TrackerResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl fmt::Debug for TrackerResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrackerResponse")
            .field("status", &self.status)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

/// Why a request got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    /// No answer in time, no connection, or the host has no public address.
    Connection,
    /// The answer is bigger than [`MAX_ANSWER_BYTES`].
    TooLarge,
}

/// The answer of the fake to one operation.
#[derive(Debug, Clone)]
pub enum FakeAnswer {
    Response(TrackerResponse),
    ConnectionError,
}

impl FakeAnswer {
    /// A JSON answer.
    pub fn json(status: u16, body: &Value) -> Self {
        Self::Response(TrackerResponse {
            status,
            body: body.to_string().into_bytes(),
        })
    }
}

/// The HTTP client of the trackers, a service so that tests can swap it.
pub struct TrackerHttp {
    fake: Option<Fake>,
}

#[derive(Default)]
struct Fake {
    /// The answers of each operation in order, and the index of the next answer. The last answer
    /// repeats.
    routes: Mutex<HashMap<String, (Vec<FakeAnswer>, usize)>>,
    sent: Mutex<Vec<TrackerRequest>>,
}

#[singleton]
async fn tracker_http() -> laravel::Result<TrackerHttp> {
    Ok(TrackerHttp::live())
}

impl TrackerHttp {
    /// The real client.
    pub fn live() -> Self {
        Self { fake: None }
    }

    /// A client that sends nothing. An operation with no answer gets `404`.
    pub fn fake() -> Self {
        Self {
            fake: Some(Fake::default()),
        }
    }

    /// Adds an answer for the operation. The operation gives its answers in order, one
    /// for each request, and then repeats the last answer.
    pub fn on(&self, operation: &str, answer: FakeAnswer) -> &Self {
        lock(&self.expect_fake().routes)
            .entry(operation.to_owned())
            .or_default()
            .0
            .push(answer);

        self
    }

    /// The requests that the fake received.
    pub fn sent(&self) -> Vec<TrackerRequest> {
        lock(&self.expect_fake().sent).clone()
    }

    /// The requests of the fake for one operation.
    pub fn sent_to(&self, operation: &str) -> Vec<TrackerRequest> {
        self.sent()
            .into_iter()
            .filter(|request| request.operation == operation)
            .collect()
    }

    fn expect_fake(&self) -> &Fake {
        self.fake.as_ref().expect("the tracker client is not faked")
    }

    /// Sends the request. A redirect is an answer like any other: the client never follows it.
    pub async fn send(&self, request: TrackerRequest) -> Result<TrackerResponse, TransportError> {
        if let Some(fake) = &self.fake {
            return fake.answer(request);
        }

        send(request).await
    }
}

impl Fake {
    fn answer(&self, request: TrackerRequest) -> Result<TrackerResponse, TransportError> {
        let answer = lock(&self.routes)
            .get_mut(request.operation)
            .and_then(|(answers, next)| {
                let answer = answers.get((*next).min(answers.len().saturating_sub(1))).cloned();
                *next += 1;

                answer
            });

        lock(&self.sent).push(request);

        match answer {
            Some(FakeAnswer::Response(response)) => Ok(response),
            Some(FakeAnswer::ConnectionError) => Err(TransportError::Connection),
            None => Ok(TrackerResponse {
                status: 404,
                body: Vec::new(),
            }),
        }
    }
}

/// The public addresses of the host, pinned for the connection. A private, loopback or metadata
/// address stops the call.
async fn pin(url: &Url) -> Result<Pin, TransportError> {
    let host = url.host_str().ok_or(TransportError::Connection)?.to_owned();
    let lookup = tokio::net::lookup_host((host.as_str(), 0));
    let mut addresses: Vec<IpAddr> = match tokio::time::timeout(TIMEOUT, lookup).await {
        Ok(Ok(found)) => found.map(|address| address.ip()).collect(),
        _ => Vec::new(),
    };
    addresses.sort_by_key(IpAddr::is_ipv6);
    addresses.dedup();

    if addresses.is_empty() || addresses.iter().any(|address| is_blocked(*address, false)) {
        tracing::warn!(host = %host, "The host of the tracker has no public address.");

        return Err(TransportError::Connection);
    }

    Ok(Pin {
        port: url.port_or_known_default().unwrap_or(443),
        host,
        addresses,
    })
}

async fn send(request: TrackerRequest) -> Result<TrackerResponse, TransportError> {
    let pin = pin(&request.url).await?;
    let client = client(Some(&pin)).map_err(|error| {
        tracing::warn!(error = %safe_cause(error), "The client of the tracker could not be built.");

        TransportError::Connection
    })?;
    let mut headers = HeaderMap::new();

    for (name, value) in &request.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(*name), HeaderValue::try_from(value.as_str())) {
            headers.insert(name, value);
        }
    }

    let mut call = client.request(request.method, request.url).headers(headers);

    if let Some(body) = &request.body {
        call = call.header(CONTENT_TYPE, "application/json").body(body.to_string());
    }

    let mut response = call.send().await.map_err(|error| {
        let (timeout, connect) = (error.is_timeout(), error.is_connect());
        tracing::warn!(timeout, connect, error = %safe_cause(error), "The request to the tracker failed.");

        TransportError::Connection
    })?;

    let status = response.status().as_u16();
    let mut body = Vec::new();

    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > MAX_ANSWER_BYTES {
                    return Err(TransportError::TooLarge);
                }

                body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => return Err(TransportError::Connection),
        }
    }

    Ok(TrackerResponse { status, body })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
