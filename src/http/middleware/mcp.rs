//! The middleware of the MCP routes, as the route middleware of `laravel/mcp` v1.4.0 and of the
//! PHP app:
//!
//! - `validate_origin`: a browser request from another site gets 403 (`ValidateOrigin`).
//! - `validate_mcp_headers`: the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers must
//!   agree with the body (`ValidateMcpHeaders`). It runs after the token check, so the server
//!   reads no body of a caller with no valid token. A `Content-Length` over `MAX_BODY` gets 413
//!   before the body is read.
//! - `ensure_product_token`: `/mcp` needs a token with a product ability (`EnsureProductToken`).
//! - `ensure_instance_admin`: `/mcp/admin` needs an owner token with only `instance_admin` that
//!   expires in 7 days or less (`EnsureInstanceAdminAccess`).

use axum::body::Body;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::mcp::protocol::{
    self, HEADER_MISMATCH, INITIALIZE_VERSIONS, INVALID_PARAMS, INVALID_REQUEST, LATEST_VERSION,
    META_CLIENT_CAPABILITIES, META_PROTOCOL_VERSION, UNSUPPORTED_PROTOCOL_VERSION,
};
use crate::services::api_tokens::ApiToken;

/// The largest MCP request body that the server reads. A JSON-RPC request of an agent is a few
/// KiB.
pub const MAX_BODY: usize = 1024 * 1024;

pub const PRODUCT_TOKEN_MESSAGE: &str =
    "This route needs an API token with a product ability. Create one with rustybar token:create --name=agent.";

pub const ADMIN_TOKEN_MESSAGE: &str =
    "This route needs an owner token with the instance_admin ability that expires in 7 days or less.";

/// Refuses an `Origin` that is not this app, `localhost`, `127.0.0.1` or `[::1]`.
#[middleware]
pub async fn validate_origin(request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(origin) = request.header("origin")
        && !origin_allowed(origin)
    {
        let body = json!({
            "jsonrpc": "2.0",
            "error": { "code": INVALID_REQUEST, "message": "Forbidden: The request origin is not allowed." },
        });

        return Ok(json_response(StatusCode::FORBIDDEN, &body));
    }

    Ok(next.run(request).await)
}

fn origin_allowed(origin: &str) -> bool {
    let Some(origin) = normalize_origin(origin) else {
        return false;
    };
    let Ok(url) = url::Url::parse(&origin) else {
        return false;
    };

    if matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
        return true;
    }

    normalize_origin(&laravel::config().app.url).is_some_and(|app| app == origin)
}

/// `scheme://host[:port]` in lowercase, with the default port removed. Only http and https.
fn normalize_origin(origin: &str) -> Option<String> {
    let url = url::Url::parse(&origin.trim().to_lowercase()).ok()?;

    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }

    let host = url.host_str()?;

    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

/// Reads the body, at most `MAX_BODY` bytes. A body over the limit is 413. Any other read error,
/// for example a connection that closes during the body, is 400.
pub async fn read_body(body: Body) -> Result<bytes::Bytes, StatusCode> {
    axum::body::to_bytes(body, MAX_BODY).await.map_err(|error| {
        if is_length_limit(&error) {
            StatusCode::PAYLOAD_TOO_LARGE
        } else {
            StatusCode::BAD_REQUEST
        }
    })
}

/// Whether the error, or an error in its source chain, is the length limit of the body.
fn is_length_limit(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);

    while let Some(error) = current {
        if error.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        current = error.source();
    }

    false
}

/// Checks the MCP headers against the body. The body is read here and given back to the request.
#[middleware]
pub async fn validate_mcp_headers(request: Request, next: Next) -> laravel::Result<Response> {
    let declared = request
        .header("content-length")
        .and_then(|value| value.trim().parse::<u64>().ok());
    if declared.is_some_and(|length| length > MAX_BODY as u64) {
        return Err(laravel::abort(StatusCode::PAYLOAD_TOO_LARGE));
    }

    let (parts, body) = request.into_http().into_parts();
    let bytes = read_body(body).await.map_err(laravel::abort)?;
    let request = Request::from_http(axum::http::Request::from_parts(parts, Body::from(bytes.clone())));

    if let Some(response) = header_mismatch(&request, &bytes) {
        return Ok(response);
    }

    Ok(next.run(request).await)
}

fn header_mismatch(request: &Request, bytes: &[u8]) -> Option<Response> {
    let body: Value = serde_json::from_slice(bytes).ok()?;
    let object = body.as_object()?;
    let id = object.get("id").filter(|id| !id.is_null())?;
    let method = object.get("method").and_then(Value::as_str)?;
    let params = object.get("params").and_then(Value::as_object);
    let meta = params.and_then(|params| params.get("_meta")).and_then(Value::as_object);
    let legacy = meta
        .is_none_or(|meta| !meta.contains_key(META_PROTOCOL_VERSION) && !meta.contains_key(META_CLIENT_CAPABILITIES));
    let name_key = match method {
        "tools/call" | "prompts/get" => Some("name"),
        "resources/read" => Some("uri"),
        "tasks/get" | "tasks/update" | "tasks/cancel" => Some("taskId"),
        _ => None,
    };
    let name = name_key
        .and_then(|key| params.and_then(|params| params.get(key)))
        .and_then(Value::as_str);
    let id = if id.is_string() || id.is_i64() {
        id.clone()
    } else {
        json!(0)
    };
    let error = |code: i64, message: String, data: Option<Value>| {
        let mut error = json!({ "code": code, "message": message });
        if let Some(data) = data {
            error["data"] = data;
        }
        Some(json_response(
            StatusCode::BAD_REQUEST,
            &json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        ))
    };

    if legacy && let Some(version) = header(request, "mcp-protocol-version").filter(|version| !version.is_empty()) {
        if version == LATEST_VERSION {
            return error(
                INVALID_PARAMS,
                format!(
                    "Invalid params: The request [_meta] is missing the required [{META_PROTOCOL_VERSION}] member."
                ),
                None,
            );
        }

        if !INITIALIZE_VERSIONS.contains(&version.as_str()) {
            return error(
                UNSUPPORTED_PROTOCOL_VERSION,
                "Unsupported protocol version".into(),
                Some(json!({ "supported": INITIALIZE_VERSIONS, "requested": printable(&version) })),
            );
        }
    }

    let checks: Vec<(&str, Option<&str>, bool)> = if legacy {
        vec![("Mcp-Method", Some(method), false), ("Mcp-Name", name, false)]
    } else {
        let version = meta
            .and_then(|meta| meta.get(META_PROTOCOL_VERSION))
            .and_then(Value::as_str);

        vec![
            ("MCP-Protocol-Version", version, true),
            ("Mcp-Method", Some(method), true),
            ("Mcp-Name", name, name_key.is_some()),
        ]
    };

    checks
        .into_iter()
        .find_map(|(header_name, expected, required)| mismatch(request, header_name, expected, required))
        .and_then(|message| error(HEADER_MISMATCH, message, None))
}

/// The header value with spaces and tabs trimmed, when it is present.
fn header(request: &Request, name: &str) -> Option<String> {
    request
        .header(name)
        .map(|value| value.trim_matches([' ', '\t']).to_owned())
}

fn mismatch(request: &Request, header_name: &str, expected: Option<&str>, required: bool) -> Option<String> {
    let Some(value) = header(request, header_name).filter(|value| !value.is_empty()) else {
        return required.then(|| format!("Header mismatch: The [{header_name}] header is required."));
    };

    if !value.bytes().all(|byte| byte == b'\t' || (0x20..=0x7e).contains(&byte)) {
        return Some(format!(
            "Header mismatch: The [{header_name}] header value contains invalid characters."
        ));
    }

    let decoded = if header_name == "Mcp-Name" {
        from_header(&value)
    } else {
        value
    };
    let expected = expected?;

    (decoded != expected).then(|| {
        format!(
            "Header mismatch: The [{header_name}] header value [{}] does not match the request body value [{expected}].",
            printable(&decoded)
        )
    })
}

/// A header value as `HeaderValue::fromHeader`: `=?base64?...?=` decodes, any other text stays.
fn from_header(value: &str) -> String {
    let Some(encoded) = value.strip_prefix("=?base64?").and_then(|rest| rest.strip_suffix("?=")) else {
        return value.to_owned();
    };

    STANDARD
        .decode(encoded)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| value.to_owned())
}

/// The value as is when it has no control character, else its base64 form.
fn printable(value: &str) -> String {
    if value.chars().any(char::is_control) {
        format!("=?base64?{}?=", STANDARD.encode(value))
    } else {
        value.to_owned()
    }
}

/// `/mcp` needs a token that allows at least one product ability.
#[middleware]
pub async fn ensure_product_token(request: Request, next: Next) -> laravel::Result<Response> {
    if !request.extension::<ApiToken>().is_some_and(ApiToken::is_product_token) {
        return Ok(pretty_message(StatusCode::FORBIDDEN, PRODUCT_TOKEN_MESSAGE));
    }

    Ok(next.run(request).await)
}

/// `/mcp/admin` needs an owner token with `instance_admin` that expires in 7 days or less.
#[middleware]
pub async fn ensure_instance_admin(request: Request, next: Next) -> laravel::Result<Response> {
    if !request.extension::<ApiToken>().is_some_and(ApiToken::is_instance_admin) {
        return Ok(pretty_message(StatusCode::FORBIDDEN, ADMIN_TOKEN_MESSAGE));
    }

    Ok(next.run(request).await)
}

/// The JSON of an aborted PHP request, which Laravel writes with `JSON_PRETTY_PRINT`.
fn pretty_message(status: StatusCode, message: &str) -> Response {
    let body = crate::services::json_text::pretty(&json!({ "message": message })).unwrap_or_default();

    raw_json(status, body)
}

/// A compact JSON-RPC answer with `/` escaped, as `laravel/mcp` writes it.
pub fn json_response(status: StatusCode, body: &Value) -> Response {
    raw_json(status, protocol::encode(body))
}

pub fn raw_json(status: StatusCode, body: String) -> Response {
    (status, [("content-type", "application/json")], body).into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use laravel::http::StatusCode;

    use super::{MAX_BODY, from_header, normalize_origin, read_body};

    #[tokio::test]
    async fn only_a_body_over_the_limit_is_413() {
        assert_eq!(read_body(Body::from("{}")).await.as_deref(), Ok(&b"{}"[..]));
        assert_eq!(
            read_body(Body::from(vec![b' '; MAX_BODY + 1])).await,
            Err(StatusCode::PAYLOAD_TOO_LARGE)
        );

        let broken = futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"{")),
            Err(std::io::Error::other("the connection closed")),
        ]);
        assert_eq!(read_body(Body::from_stream(broken)).await, Err(StatusCode::BAD_REQUEST));
    }

    #[test]
    fn an_origin_is_normalized() {
        assert_eq!(
            normalize_origin("HTTPS://Example.com:443").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            normalize_origin("http://localhost:3000").as_deref(),
            Some("http://localhost:3000")
        );
        assert_eq!(normalize_origin("http://[::1]").as_deref(), Some("http://[::1]"));
        assert_eq!(normalize_origin("ftp://example.com"), None);
        assert_eq!(normalize_origin("null"), None);
    }

    #[test]
    fn a_base64_header_decodes() {
        assert_eq!(from_header("=?base64?bGlzdC1wcm9qZWN0cw==?="), "list-projects");
        assert_eq!(from_header("list-projects"), "list-projects");
    }
}
