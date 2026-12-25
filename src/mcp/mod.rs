//! The two MCP servers of Mothtrap, as `laravel/mcp` v1.4.0 served them in the PHP app.
//!
//! - The product server (`mothtrap`) at `POST /mcp`. An agent reads the issues of the projects of
//!   the token user and changes their state. Each tool needs one token ability.
//! - The instance-admin server (`mothtrap instance admin`). It runs over stdio
//!   (`mcp:start mothtrap-admin`), and at `POST /mcp/admin` only when `MCP_ADMIN_ENABLED=true`.
//!
//! `protocol` is the JSON-RPC handler that both transports share. The tool definitions (names,
//! descriptions, input schemas and annotations) are the committed output of the PHP servers in
//! `resources/mcp/`, so `tools/list` stays the same.

pub mod admin;
pub mod args;
pub mod product;
pub mod protocol;
pub mod text;

use std::sync::LazyLock;

use serde_json::Value;

use crate::services::api_tokens::ApiToken;

/// The handle of `mcp:start` for each server.
pub const PRODUCT_HANDLE: &str = "mothtrap";
pub const ADMIN_HANDLE: &str = "mothtrap-admin";

/// The server that a request goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerKind {
    Product,
    Admin,
}

impl ServerKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Product => "mothtrap",
            Self::Admin => "mothtrap instance admin",
        }
    }

    /// The version of the app (`APP_VERSION` of the image, or the version of the crate), so a
    /// client sees which Mothtrap instance it talks to. Both servers have the same version.
    pub fn version(self) -> String {
        crate::services::instance_status::version()
    }

    pub fn instructions(self) -> &'static str {
        match self {
            Self::Product => include_str!("../../resources/mcp/product-instructions.md"),
            Self::Admin => include_str!("../../resources/mcp/admin-instructions.md"),
        }
    }

    /// The definition of each tool, in the order of `tools/list`.
    pub fn definitions(self) -> &'static [Value] {
        static PRODUCT: LazyLock<Vec<Value>> = LazyLock::new(|| {
            serde_json::from_str(include_str!("../../resources/mcp/product-tools.json"))
                .expect("resources/mcp/product-tools.json is a JSON list")
        });
        static ADMIN: LazyLock<Vec<Value>> = LazyLock::new(|| {
            serde_json::from_str(include_str!("../../resources/mcp/admin-tools.json"))
                .expect("resources/mcp/admin-tools.json is a JSON list")
        });

        match self {
            Self::Product => &PRODUCT,
            Self::Admin => &ADMIN,
        }
    }
}

/// How the call came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Http,
    Stdio,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Stdio => "stdio",
        }
    }
}

/// The caller of one request: the token of an HTTP request, or nobody over stdio.
#[derive(Debug, Clone)]
pub struct Caller {
    pub token: Option<ApiToken>,
    pub transport: Transport,
}

impl Caller {
    pub fn http(token: ApiToken) -> Self {
        Self {
            token: Some(token),
            transport: Transport::Http,
        }
    }

    pub fn stdio() -> Self {
        Self {
            token: None,
            transport: Transport::Stdio,
        }
    }
}

/// The result of one tool call, as the `Response` kinds of `laravel/mcp`.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolOutput {
    /// `Response::structured`: the compact JSON as text, and the value as `structuredContent`.
    Structured(Value),
    /// `Response::text`.
    Text(String),
    /// `Response::error`: a text with `isError: true`.
    Error(String),
}

impl ToolOutput {
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// The `result` of `tools/call`.
    pub fn into_result(self) -> Value {
        match self {
            Self::Structured(value) => serde_json::json!({
                "content": [{ "type": "text", "text": protocol::compact(&value) }],
                "isError": false,
                "structuredContent": value,
            }),
            Self::Text(text) => serde_json::json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false,
            }),
            Self::Error(text) => serde_json::json!({
                "content": [{ "type": "text", "text": text }],
                "isError": true,
            }),
        }
    }
}
