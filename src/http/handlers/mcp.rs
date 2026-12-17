//! The HTTP transport of the MCP servers, as `HttpTransport` of `laravel/mcp`: one JSON-RPC
//! message in the body, one answer as JSON, a stream as server-sent events, and 202 with an empty
//! body for a notification. `GET` and `DELETE` answer 405 with `Allow: POST`.
//!
//! The handlers take the raw request: the `Request` extractor parses a JSON body, and the MCP
//! server must answer a parse error itself.

use std::fmt::Write as _;

use axum::extract::Request as RawRequest;
use laravel::prelude::*;

use crate::http::middleware::mcp::{raw_json, read_body};
use crate::mcp::protocol::{self, Reply};
use crate::mcp::{Caller, ServerKind};
use crate::services::api_tokens::ApiToken;

/// `POST /mcp`: the product server.
pub async fn product(request: RawRequest) -> Response {
    serve(ServerKind::Product, request).await
}

/// `POST /mcp/admin`: the instance-admin server, when `MCP_ADMIN_ENABLED=true`.
pub async fn admin(request: RawRequest) -> Response {
    serve(ServerKind::Admin, request).await
}

/// `GET` and `DELETE` of an MCP path.
pub async fn method_not_allowed() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [("allow", "POST")], "").into_response()
}

async fn serve(server: ServerKind, request: RawRequest) -> Response {
    let Some(token) = request.extensions().get::<ApiToken>().cloned() else {
        return crate::http::middleware::unauthenticated();
    };
    let body = match read_body(request.into_body()).await {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    let reply = protocol::handle(server, &Caller::http(token), &body).await;
    let status = protocol::http_status(&reply);

    match reply {
        Reply::None => raw_json(status, String::new()),
        Reply::One(message) => raw_json(status, protocol::encode(&message)),
        Reply::Stream(messages) => {
            let body = messages.iter().fold(String::new(), |mut body, message| {
                let _ = write!(body, "data: {}\n\n", protocol::encode(message));
                body
            });

            (
                StatusCode::OK,
                [("content-type", "text/event-stream"), ("x-accel-buffering", "no")],
                body,
            )
                .into_response()
        }
    }
}
