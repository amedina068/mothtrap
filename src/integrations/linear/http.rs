//! The only network path of the Linear calls. It is a service, so tests swap it for
//! [`LinearHttp::fake`], which answers each GraphQL operation from a table. No test calls the real
//! Linear API.
//!
//! The live client is the client of the alert webhooks (`alerts::webhook_http::client`): no
//! proxy, no redirect, a 10-second limit and the connection pinned to the public addresses of
//! `api.linear.app`. It reads at most 2 MiB of an answer.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use laravel::container::singleton;
use reqwest::Url;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;

use crate::alerts::webhook_http::{TIMEOUT, client, safe_cause};
use crate::alerts::webhook_url::{Pin, is_blocked};

/// The most bytes of an answer that a call reads.
pub const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;

/// One GraphQL request to Linear. `Debug` hides the headers and the variables, because the
/// `Authorization` header holds the key.
#[derive(Clone)]
pub struct LinearRequest {
    pub url: Url,
    pub headers: Vec<(String, String)>,
    /// The JSON body: `operationName`, `query` and `variables`.
    pub body: Value,
}

impl fmt::Debug for LinearRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinearRequest")
            .field("url", &self.url.as_str())
            .field("operation", &self.operation())
            .finish_non_exhaustive()
    }
}

impl LinearRequest {
    /// The value of a header, by a name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The `operationName` of the body.
    pub fn operation(&self) -> &str {
        self.body
            .get("operationName")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The `variables` of the body, or `Null`.
    pub fn variables(&self) -> &Value {
        self.body.get("variables").unwrap_or(&Value::Null)
    }
}

/// The answer of Linear. `Debug` shows only the length of the body.
#[derive(Clone, PartialEq, Eq)]
pub struct LinearResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl fmt::Debug for LinearResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinearResponse")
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
    Response(LinearResponse),
    ConnectionError,
}

impl FakeAnswer {
    /// A JSON answer.
    pub fn json(status: u16, body: &Value) -> Self {
        Self::Response(LinearResponse {
            status,
            body: body.to_string().into_bytes(),
        })
    }
}

/// The Linear HTTP client, a service so that tests can swap it.
pub struct LinearHttp {
    fake: Option<Fake>,
}

#[derive(Default)]
struct Fake {
    /// The answers of each operation in order, and the index of the next answer. The last answer
    /// repeats.
    routes: Mutex<HashMap<String, (Vec<FakeAnswer>, usize)>>,
    sent: Mutex<Vec<LinearRequest>>,
}

#[singleton]
async fn linear_http() -> laravel::Result<LinearHttp> {
    Ok(LinearHttp::live())
}

impl LinearHttp {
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

    /// Adds an answer for the GraphQL operation. The operation gives its answers in order, one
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
    pub fn sent(&self) -> Vec<LinearRequest> {
        lock(&self.expect_fake().sent).clone()
    }

    /// The requests of the fake for one operation.
    pub fn sent_to(&self, operation: &str) -> Vec<LinearRequest> {
        self.sent()
            .into_iter()
            .filter(|request| request.operation() == operation)
            .collect()
    }

    fn expect_fake(&self) -> &Fake {
        self.fake.as_ref().expect("the Linear client is not faked")
    }

    /// Sends the request. A redirect is an answer like any other: the client never follows it.
    pub async fn send(&self, request: LinearRequest) -> Result<LinearResponse, TransportError> {
        if let Some(fake) = &self.fake {
            return fake.answer(request);
        }

        send(request).await
    }
}

impl Fake {
    fn answer(&self, request: LinearRequest) -> Result<LinearResponse, TransportError> {
        let answer = lock(&self.routes)
            .get_mut(request.operation())
            .and_then(|(answers, next)| {
                let answer = answers.get((*next).min(answers.len().saturating_sub(1))).cloned();
                *next += 1;

                answer
            });

        lock(&self.sent).push(request);

        match answer {
            Some(FakeAnswer::Response(response)) => Ok(response),
            Some(FakeAnswer::ConnectionError) => Err(TransportError::Connection),
            None => Ok(LinearResponse {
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
        tracing::warn!(host = %host, "The Linear host has no public address.");

        return Err(TransportError::Connection);
    }

    Ok(Pin {
        port: url.port_or_known_default().unwrap_or(443),
        host,
        addresses,
    })
}

async fn send(request: LinearRequest) -> Result<LinearResponse, TransportError> {
    let pin = pin(&request.url).await?;
    let client = client(Some(&pin)).map_err(|error| {
        tracing::warn!(error = %safe_cause(error), "The Linear client could not be built.");

        TransportError::Connection
    })?;
    let mut headers = HeaderMap::new();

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
        .body(request.body.to_string())
        .send()
        .await
        .map_err(|error| {
            let (timeout, connect) = (error.is_timeout(), error.is_connect());
            tracing::warn!(timeout, connect, error = %safe_cause(error), "The Linear request failed.");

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

    Ok(LinearResponse { status, body })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
