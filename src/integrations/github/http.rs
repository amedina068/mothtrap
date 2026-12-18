//! The only network path of the GitHub calls. It is a service, so tests swap it for
//! [`GithubHttp::fake`], which answers DNS from a table and answers each request from a route
//! table. No test calls the real GitHub API.
//!
//! The live client is the client of the alert webhooks (`alerts::webhook_http::client`): no
//! proxy, no redirect, a 10-second limit and the connection pinned to the addresses that passed
//! the SSRF guard (`integrations::github::guard`). It reads at most 2 MiB of an answer.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use laravel::container::singleton;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Url};
use serde_json::Value;

use crate::alerts::webhook_http::{TIMEOUT, client, safe_cause};
use crate::alerts::webhook_url::Pin;

/// The most bytes of an answer that a call reads.
pub const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;

/// One request to GitHub. `Debug` hides the value of the `Authorization` header and the body.
#[derive(Clone)]
pub struct GithubRequest {
    pub method: Method,
    pub url: Url,
    pub pin: Option<Pin>,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

impl fmt::Debug for GithubRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                if name.eq_ignore_ascii_case("authorization") {
                    (name.as_str(), "[redacted]")
                } else {
                    (name.as_str(), value.as_str())
                }
            })
            .collect();

        f.debug_struct("GithubRequest")
            .field("method", &self.method)
            .field("url", &self.url.as_str())
            .field("pin", &self.pin)
            .field("headers", &headers)
            .field("body_bytes", &self.body.as_ref().map(String::len))
            .finish()
    }
}

impl GithubRequest {
    /// The value of a header, by a name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The JSON body, or `Null`.
    pub fn json(&self) -> Value {
        self.body
            .as_deref()
            .and_then(|body| serde_json::from_str(body).ok())
            .unwrap_or(Value::Null)
    }
}

/// The answer of GitHub. The header names are in lowercase. `Debug` shows only the length of the
/// body, because an answer can hold a token or a key.
#[derive(Clone, PartialEq, Eq)]
pub struct GithubResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl fmt::Debug for GithubResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubResponse")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

impl GithubResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Why a request got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    /// No answer in time, or no connection.
    Connection,
    /// The answer is bigger than [`MAX_ANSWER_BYTES`].
    TooLarge,
}

/// The GitHub HTTP client, a service so that tests can swap it.
pub struct GithubHttp {
    fake: Option<Fake>,
}

#[derive(Default)]
struct Fake {
    dns: Mutex<HashMap<String, Vec<String>>>,
    routes: Mutex<Vec<FakeRoute>>,
    sent: Mutex<Vec<GithubRequest>>,
}

struct FakeRoute {
    method: Method,
    path: String,
    /// The answers in order. The last answer repeats.
    answers: Vec<FakeAnswer>,
    /// The index of the next answer.
    next: usize,
}

/// The answer of the fake to a request of one route.
#[derive(Debug, Clone)]
pub enum FakeAnswer {
    Response(GithubResponse),
    ConnectionError,
}

impl FakeAnswer {
    /// A JSON answer.
    pub fn json(status: u16, body: &Value) -> Self {
        Self::Response(GithubResponse {
            status,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.to_string().into_bytes(),
        })
    }

    /// The answer with one more header.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        if let Self::Response(response) = &mut self {
            response.headers.push((name.to_ascii_lowercase(), value.to_owned()));
        }

        self
    }
}

#[singleton]
async fn github_http() -> laravel::Result<GithubHttp> {
    Ok(GithubHttp::live())
}

impl GithubHttp {
    /// The real client.
    pub fn live() -> Self {
        Self { fake: None }
    }

    /// A client that sends nothing. `github.com` and `api.github.com` resolve to a public address
    /// of GitHub. A request with no route gets `404`.
    pub fn fake() -> Self {
        let http = Self {
            fake: Some(Fake::default()),
        };
        http.dns("github.com", &["140.82.112.3"])
            .dns("api.github.com", &["140.82.112.6"]);

        http
    }

    /// Sets the DNS answer of the fake for one host.
    pub fn dns(&self, host: &str, addresses: &[&str]) -> &Self {
        lock(&self.expect_fake().dns).insert(
            host.to_owned(),
            addresses.iter().map(|address| (*address).to_owned()).collect(),
        );
        self
    }

    /// Adds an answer for the method and the URL path. A path ends at the `?` of the query. The
    /// route gives its answers in order, one for each request, and then repeats the last answer.
    pub fn on(&self, method: &str, path: &str, answer: FakeAnswer) -> &Self {
        let method = Method::from_bytes(method.as_bytes()).expect("an HTTP method");
        let mut routes = lock(&self.expect_fake().routes);

        match routes
            .iter_mut()
            .find(|route| route.method == method && route.path == path)
        {
            Some(route) => route.answers.push(answer),
            None => routes.push(FakeRoute {
                method,
                path: path.to_owned(),
                answers: vec![answer],
                next: 0,
            }),
        }

        drop(routes);
        self
    }

    /// The requests that the fake received.
    pub fn sent(&self) -> Vec<GithubRequest> {
        lock(&self.expect_fake().sent).clone()
    }

    /// The requests of the fake to one URL path.
    pub fn sent_to(&self, path: &str) -> Vec<GithubRequest> {
        self.sent()
            .into_iter()
            .filter(|request| request.url.path() == path)
            .collect()
    }

    fn expect_fake(&self) -> &Fake {
        self.fake.as_ref().expect("the GitHub client is not faked")
    }

    /// The A and AAAA addresses of the host, with no duplicates. A failed lookup gives no address.
    pub async fn resolve(&self, host: &str) -> Vec<IpAddr> {
        let found: Vec<IpAddr> = if let Some(fake) = &self.fake {
            lock(&fake.dns)
                .get(host)
                .map(|addresses| addresses.iter().filter_map(|address| address.parse().ok()).collect())
                .unwrap_or_default()
        } else {
            match tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, 0))).await {
                Ok(Ok(addresses)) => addresses.map(|address| address.ip()).collect(),
                _ => Vec::new(),
            }
        };
        let mut addresses = Vec::new();

        for address in found {
            if !addresses.contains(&address) {
                addresses.push(address);
            }
        }

        addresses
    }

    /// Sends the request. A redirect is an answer like any other: the client never follows it.
    pub async fn send(&self, request: GithubRequest) -> Result<GithubResponse, TransportError> {
        if let Some(fake) = &self.fake {
            return fake.answer(request);
        }

        send(request).await
    }
}

impl Fake {
    fn answer(&self, request: GithubRequest) -> Result<GithubResponse, TransportError> {
        let answer = {
            let mut routes = lock(&self.routes);

            routes
                .iter_mut()
                .find(|route| route.method == request.method && route.path == request.url.path())
                .and_then(|route| {
                    let answer = route.answers.get(route.next.min(route.answers.len() - 1)).cloned();
                    route.next += 1;

                    answer
                })
        };

        lock(&self.sent).push(request);

        match answer {
            Some(FakeAnswer::Response(response)) => Ok(response),
            Some(FakeAnswer::ConnectionError) => Err(TransportError::Connection),
            None => Ok(GithubResponse {
                status: 404,
                headers: Vec::new(),
                body: br#"{"message":"Not Found"}"#.to_vec(),
            }),
        }
    }
}

async fn send(request: GithubRequest) -> Result<GithubResponse, TransportError> {
    let client = client(request.pin.as_ref()).map_err(|error| {
        tracing::warn!(error = %safe_cause(error), "The GitHub client could not be built.");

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

    let mut builder = client.request(request.method, request.url).headers(headers);

    if let Some(body) = request.body {
        builder = builder.body(body);
    }

    let mut response = builder.send().await.map_err(|error| {
        let (timeout, connect) = (error.is_timeout(), error.is_connect());
        tracing::warn!(timeout, connect, error = %safe_cause(error), "The GitHub request failed.");

        TransportError::Connection
    })?;

    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned())))
        .collect();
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

    Ok(GithubResponse { status, headers, body })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
