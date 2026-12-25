//! The JSON-RPC handler of both MCP servers, with the rules of `Laravel\Mcp\Server::handle` in
//! `laravel/mcp` v1.4.0:
//!
//! - Invalid JSON is a parse error (-32700). A JSON value that is not an object, and a batch
//!   array, is an invalid request (-32600). PHP reads `{}` and `[]` as the same empty array.
//! - A message with no `id` is a notification. It gets no answer, and HTTP answers 202.
//! - A request with `_meta` protocol keys uses the 2026-07-28 protocol: the meta must be
//!   complete, the version must be `2026-07-28`, and `initialize` and `ping` do not exist.
//!   Its results start with `resultType` and end with the server info in `_meta`.
//! - An unknown method is -32601. An unknown tool is -32602. A tool that the abilities of the token
//!   do not allow is a tool error (`missing_ability`), not a protocol error.
//! - `subscriptions/listen` answers with two messages: a notification, then the result.
//!
//! The JSON text escapes `/` as `\/`, as `json_encode` without `JSON_UNESCAPED_SLASHES`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::http::StatusCode;
use serde_json::{Map, Value, json};

use super::{Caller, ServerKind, admin, args, product};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const HEADER_MISMATCH: i64 = -32020;
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

/// The protocol version of a request with `_meta` protocol keys.
pub const LATEST_VERSION: &str = "2026-07-28";

/// The versions that `initialize` accepts. Another version gets the first one.
pub const INITIALIZE_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

pub const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const META_CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
pub const META_SUBSCRIPTION_ID: &str = "io.modelcontextprotocol/subscriptionId";

/// Every tool of a server is on one page, so a client that does not follow `nextCursor` still
/// sees all of them.
const PAGE_SIZE: usize = 50;

/// The methods of a server.
const METHODS: [&str; 12] = [
    "tools/list",
    "tools/call",
    "resources/list",
    "resources/read",
    "resources/templates/list",
    "prompts/list",
    "prompts/get",
    "completion/complete",
    "server/discover",
    "initialize",
    "ping",
    "subscriptions/listen",
];

/// The methods whose 2026-07-28 result has cache hints.
const CACHEABLE: [&str; 6] = [
    "server/discover",
    "tools/list",
    "prompts/list",
    "resources/list",
    "resources/templates/list",
    "resources/read",
];

/// The answer to one message.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// A notification: no answer.
    None,
    /// One JSON-RPC message.
    One(Value),
    /// More than one message, in order. HTTP sends them as server-sent events.
    Stream(Vec<Value>),
}

/// A JSON-RPC error with the id of the request when the id is a string or a number.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub id: Option<Box<Value>>,
    pub code: i64,
    pub message: String,
    pub data: Option<Box<Value>>,
}

impl RpcError {
    pub fn new(id: Option<&Value>, code: i64, message: impl Into<String>) -> Self {
        Self {
            id: id.filter(|id| is_id(id)).cloned().map(Box::new),
            code,
            message: message.into(),
            data: None,
        }
    }

    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(Box::new(data));
        self
    }

    pub fn into_message(self) -> Value {
        let mut error = Map::new();
        error.insert("code".into(), json!(self.code));
        error.insert("message".into(), json!(self.message));
        if let Some(data) = self.data {
            error.insert("data".into(), *data);
        }

        let mut message = Map::new();
        message.insert("jsonrpc".into(), json!("2.0"));
        if let Some(id) = self.id {
            message.insert("id".into(), *id);
        }
        message.insert("error".into(), Value::Object(error));

        Value::Object(message)
    }
}

/// A request that passed the envelope checks.
struct Request<'a> {
    id: &'a Value,
    method: &'a str,
    params: Map<String, Value>,
}

impl Request<'_> {
    fn meta(&self) -> Option<&Map<String, Value>> {
        self.params.get("_meta").and_then(as_object)
    }

    /// A request with no protocol keys in `_meta` uses the protocol of `initialize`.
    fn is_legacy(&self) -> bool {
        self.meta().is_none_or(|meta| {
            !meta.contains_key(META_PROTOCOL_VERSION) && !meta.contains_key(META_CLIENT_CAPABILITIES)
        })
    }

    fn error(&self, code: i64, message: impl Into<String>) -> RpcError {
        RpcError::new(Some(self.id), code, message)
    }
}

/// Handles one raw message of either transport.
pub async fn handle(server: ServerKind, caller: &Caller, raw: &[u8]) -> Reply {
    match handle_message(server, caller, raw).await {
        Ok(reply) => reply,
        Err(error) => Reply::One(error.into_message()),
    }
}

async fn handle_message(server: ServerKind, caller: &Caller, raw: &[u8]) -> Result<Reply, RpcError> {
    let message: Value = serde_json::from_slice(raw).map_err(|_| {
        RpcError::new(
            None,
            PARSE_ERROR,
            "Parse error: Invalid JSON was received by the server.",
        )
    })?;

    let object = match message {
        Value::Object(object) => object,
        Value::Array(items) if items.is_empty() => Map::new(),
        _ => {
            return Err(RpcError::new(
                None,
                INVALID_REQUEST,
                "Invalid Request: The request must be a JSON object.",
            ));
        }
    };

    if !object.contains_key("id") {
        check_notification(&object)?;

        return Ok(Reply::None);
    }

    let request = check_request(&object)?;

    if !request.is_legacy() {
        check_protocol_meta(&request)?;
    }

    let legacy_only = matches!(request.method, "initialize" | "ping");

    if !METHODS.contains(&request.method) || (legacy_only && !request.is_legacy()) {
        return Err(request.error(
            METHOD_NOT_FOUND,
            format!("The method [{}] was not found.", request.method),
        ));
    }

    let messages = run(server, caller, &request).await?;
    let mut messages: Vec<Value> = messages
        .into_iter()
        .map(|message| finish(server, &request, message))
        .collect();

    Ok(match messages.len() {
        1 => Reply::One(messages.remove(0)),
        _ => Reply::Stream(messages),
    })
}

fn check_notification(object: &Map<String, Value>) -> Result<(), RpcError> {
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(RpcError::new(
            None,
            INVALID_REQUEST,
            "Invalid Request: Invalid JSON-RPC version. Must be \"2.0\".",
        ));
    }

    if !object.get("method").is_some_and(Value::is_string) {
        return Err(RpcError::new(
            None,
            INVALID_REQUEST,
            "Invalid Request: Invalid or missing \"method\". Must be a string.",
        ));
    }

    if object.get("params").is_some_and(|params| as_object(params).is_none()) {
        return Err(RpcError::new(
            None,
            INVALID_PARAMS,
            "Invalid params: The [params] member must be an object.",
        ));
    }

    Ok(())
}

fn check_request(object: &Map<String, Value>) -> Result<Request<'_>, RpcError> {
    let id = &object["id"];

    if !is_id(id) {
        return Err(RpcError::new(
            None,
            INVALID_REQUEST,
            "Invalid Request: The [id] member must be a string, number.",
        ));
    }

    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(RpcError::new(
            Some(id),
            INVALID_REQUEST,
            "Invalid Request: The [jsonrpc] member must be exactly [2.0].",
        ));
    }

    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Err(RpcError::new(
            Some(id),
            INVALID_REQUEST,
            "Invalid Request: The [method] member is required and must be a string.",
        ));
    };

    let params = match object.get("params") {
        None | Some(Value::Null) => Map::new(),
        Some(params) => as_object(params).cloned().ok_or_else(|| {
            RpcError::new(
                Some(id),
                INVALID_PARAMS,
                "Invalid params: The [params] member must be an object.",
            )
        })?,
    };

    Ok(Request { id, method, params })
}

fn check_protocol_meta(request: &Request<'_>) -> Result<(), RpcError> {
    let meta = request.meta().cloned().unwrap_or_default();
    let missing = |key: &str| {
        request.error(
            INVALID_PARAMS,
            format!("Invalid params: The request [_meta] is missing the required [{key}] member."),
        )
    };

    let version = meta
        .get(META_PROTOCOL_VERSION)
        .and_then(Value::as_str)
        .ok_or_else(|| missing(META_PROTOCOL_VERSION))?;

    if meta.get(META_CLIENT_CAPABILITIES).and_then(as_object).is_none() {
        return Err(missing(META_CLIENT_CAPABILITIES));
    }

    if version != LATEST_VERSION {
        return Err(request
            .error(UNSUPPORTED_PROTOCOL_VERSION, "Unsupported protocol version")
            .with_data(json!({ "supported": [LATEST_VERSION], "requested": version })));
    }

    Ok(())
}

/// Runs the method and returns its messages: one result, or more for a stream.
async fn run(server: ServerKind, caller: &Caller, request: &Request<'_>) -> Result<Vec<Value>, RpcError> {
    let result = match request.method {
        "initialize" => initialize(server, request),
        "ping" => json!({}),
        "server/discover" => json!({
            "supportedVersions": [LATEST_VERSION],
            "capabilities": capabilities(),
            "instructions": server.instructions(),
        }),
        "tools/list" => tools_list(server, caller, request)?,
        "tools/call" => tools_call(server, caller, request).await?,
        "resources/list" => empty_list(request, "resources")?,
        "resources/templates/list" => empty_list(request, "resourceTemplates")?,
        "prompts/list" => empty_list(request, "prompts")?,
        "resources/read" => return Err(resources_read(request)),
        "prompts/get" => return Err(prompts_get(request)),
        "completion/complete" => {
            return Err(request.error(METHOD_NOT_FOUND, "Server does not support completions capability."));
        }
        "subscriptions/listen" => {
            let meta = json!({ META_SUBSCRIPTION_ID: request.id });
            let acknowledged = json!({
                "jsonrpc": "2.0",
                "method": "notifications/subscriptions/acknowledged",
                "params": { "_meta": meta, "notifications": {} },
            });

            return Ok(vec![
                acknowledged,
                result_message(request.id, &json!({ "_meta": meta })),
            ]);
        }
        _ => unreachable!("the method list holds each method"),
    };

    Ok(vec![result_message(request.id, &result)])
}

fn result_message(id: &Value, result: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Adds the result fields of the 2026-07-28 protocol to a result message: `resultType` first,
/// then the cache hints of a cacheable method, the result, and the server info in `_meta`.
fn finish(server: ServerKind, request: &Request<'_>, mut message: Value) -> Value {
    if request.is_legacy() {
        return message;
    }

    let Some(Value::Object(mut result)) = message.get_mut("result").map(Value::take) else {
        return message;
    };
    let mut finished = Map::new();
    finished.insert("resultType".into(), json!("complete"));

    let has_state = request.params.contains_key("inputResponses") || request.params.contains_key("requestState");

    if CACHEABLE.contains(&request.method) && !has_state {
        finished.insert("ttlMs".into(), json!(0));
        finished.insert("cacheScope".into(), json!("private"));
    }

    let mut meta = match result.shift_remove("_meta") {
        Some(Value::Object(meta)) => meta,
        _ => Map::new(),
    };
    finished.extend(result);
    meta.insert(
        META_SERVER_INFO.into(),
        json!({ "name": server.name(), "version": server.version() }),
    );
    finished.insert("_meta".into(), Value::Object(meta));
    message["result"] = Value::Object(finished);

    message
}

fn capabilities() -> Value {
    json!({
        "tools": { "listChanged": false },
        "resources": { "listChanged": false },
        "prompts": { "listChanged": false },
    })
}

fn initialize(server: ServerKind, request: &Request<'_>) -> Value {
    let requested = request.params.get("protocolVersion").and_then(Value::as_str);
    let version = requested
        .filter(|version| INITIALIZE_VERSIONS.contains(version))
        .unwrap_or(INITIALIZE_VERSIONS[0]);

    json!({
        "protocolVersion": version,
        "capabilities": capabilities(),
        "serverInfo": { "name": server.name(), "version": server.version() },
        "instructions": server.instructions(),
    })
}

/// The checks of `cursor` and `per_page` of each list method, and the offset and size.
fn list_page(request: &Request<'_>) -> Result<(usize, usize), RpcError> {
    let mut messages = Vec::new();
    let cursor = request.params.get("cursor").filter(|cursor| !cursor.is_null());
    let per_page = request.params.get("per_page").filter(|per_page| !per_page.is_null());

    if cursor.is_some_and(|cursor| !cursor.is_string()) {
        messages.push("The cursor field must be a string.");
    }

    let size = match per_page.map(Value::as_i64) {
        None => None,
        Some(Some(size)) => {
            if size < 1 {
                messages.push("The per page field must be at least 1.");
            }

            Some(size.max(1) as usize)
        }
        Some(None) => {
            messages.push("The per page field must be an integer.");
            None
        }
    };

    if !messages.is_empty() {
        return Err(request.error(INVALID_PARAMS, messages.join(" ")));
    }

    let offset = cursor.and_then(Value::as_str).map_or(0, cursor_offset);

    Ok((offset, size.unwrap_or(PAGE_SIZE).min(PAGE_SIZE)))
}

/// The offset of a list cursor: base64 of `{"offset":N}`. A bad cursor is the first page.
fn cursor_offset(cursor: &str) -> usize {
    STANDARD
        .decode(cursor)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.get("offset").and_then(Value::as_i64))
        .map_or(0, |offset| offset.max(0) as usize)
}

fn empty_list(request: &Request<'_>, key: &str) -> Result<Value, RpcError> {
    list_page(request)?;

    Ok(json!({ key: [] }))
}

fn tools_list(server: ServerKind, caller: &Caller, request: &Request<'_>) -> Result<Value, RpcError> {
    let (offset, size) = list_page(request)?;
    let tools: Vec<&Value> = visible_tools(server, caller).collect();
    let page: Vec<&Value> = tools.iter().skip(offset).take(size).copied().collect();
    let mut result = json!({ "tools": page });

    if tools.len() > offset + size {
        let cursor = STANDARD.encode(json!({ "offset": offset + size }).to_string());
        result["nextCursor"] = json!(cursor);
    }

    Ok(result)
}

/// The tools that the caller can see. A product token sees only the tools of its abilities.
fn visible_tools(server: ServerKind, caller: &Caller) -> impl Iterator<Item = &'static Value> + '_ {
    server.definitions().iter().filter(move |tool| {
        let name = tool["name"].as_str().unwrap_or_default();

        match server {
            ServerKind::Product => product::is_visible(caller, name),
            ServerKind::Admin => true,
        }
    })
}

async fn tools_call(server: ServerKind, caller: &Caller, request: &Request<'_>) -> Result<Value, RpcError> {
    let name = match request.params.get("name") {
        None | Some(Value::Null) => return Err(request.error(INVALID_PARAMS, "Missing [name] parameter.")),
        Some(Value::String(name)) => name.as_str(),
        Some(_) => return Err(request.error(INVALID_PARAMS, "The name field must be a string.")),
    };

    let Some(tool) = server.definitions().iter().find(|tool| tool["name"] == name) else {
        return Err(request.error(INVALID_PARAMS, format!("Tool [{name}] not found.")));
    };

    let arguments = match request.params.get("arguments") {
        None => Map::new(),
        Some(arguments) => as_object(arguments).cloned().ok_or_else(|| {
            request.error(
                INVALID_PARAMS,
                "Invalid params: The [arguments] member must be an object.",
            )
        })?,
    };

    // The tool exists, but the token cannot use it. `product::call` answers `missing_ability`, which
    // names the ability. An error for the arguments first would hide the cause.
    let refused = server == ServerKind::Product && !product::is_visible(caller, name);

    if !refused && let Some(message) = unknown_arguments(name, tool, &arguments) {
        return Ok(args::invalid_arguments(&message).into_result());
    }

    let output = match server {
        ServerKind::Product => product::call(caller, name, &arguments).await,
        ServerKind::Admin => admin::call(caller, name, &arguments).await,
    };

    Ok(output.into_result())
}

/// The arguments of v0.2.0 that a tool refuses with a message of its own, for example
/// "Use `muted_until`.".
const OLD_ARGUMENTS: [(&str, &str); 1] = [("mute-issue", "until")];

/// The error for the arguments that the input schema of the tool does not list. The tool would
/// ignore them, and the agent would believe that they applied, for example a `limit`.
fn unknown_arguments(name: &str, tool: &Value, arguments: &Map<String, Value>) -> Option<String> {
    let properties = tool["inputSchema"]["properties"].as_object();
    let known = |key: &str| {
        properties.is_some_and(|properties| properties.contains_key(key)) || OLD_ARGUMENTS.contains(&(name, key))
    };
    let unknown: Vec<&str> = arguments.keys().map(String::as_str).filter(|key| !known(key)).collect();

    if unknown.is_empty() {
        return None;
    }

    let listed = |names: Vec<&str>| match names.as_slice() {
        [] => "no arguments".to_owned(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let (field, verb) = if unknown.len() == 1 {
        ("argument", "is")
    } else {
        ("arguments", "are")
    };
    let takes: Vec<&str> = properties
        .map(|map| map.keys().map(String::as_str).collect())
        .unwrap_or_default();

    Some(format!(
        "The {} {field} {verb} not allowed. {name} takes {}.",
        listed(unknown),
        listed(takes),
    ))
}

fn resources_read(request: &Request<'_>) -> RpcError {
    match request.params.get("uri") {
        Some(Value::String(uri)) if !uri.is_empty() => request
            .error(INVALID_PARAMS, format!("Resource [{uri}] not found."))
            .with_data(json!({ "uri": uri })),
        Some(value) if !value.is_null() && !value.is_string() => {
            request.error(INVALID_PARAMS, "The uri field must be a string.")
        }
        _ => request.error(INVALID_PARAMS, "Missing [uri] parameter."),
    }
}

fn prompts_get(request: &Request<'_>) -> RpcError {
    match request.params.get("name") {
        Some(Value::String(name)) if !name.is_empty() => {
            request.error(INVALID_PARAMS, format!("Prompt [{name}] not found."))
        }
        Some(value) if !value.is_null() && !value.is_string() => {
            request.error(INVALID_PARAMS, "The name field must be a string.")
        }
        _ => request.error(INVALID_PARAMS, "Missing [name] parameter."),
    }
}

/// An id is a string or an integer, as `is_int || is_string` in PHP.
fn is_id(id: &Value) -> bool {
    id.is_string() || id.is_i64() || id.is_u64()
}

/// A PHP object: a JSON object, or an empty array (PHP reads `{}` and `[]` the same).
fn as_object(value: &Value) -> Option<&Map<String, Value>> {
    static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);

    match value {
        Value::Object(object) => Some(object),
        Value::Array(items) if items.is_empty() => Some(&EMPTY),
        _ => None,
    }
}

/// The JSON-RPC text of a message: compact, with Unicode as is and `/` as `\/`. A `/` appears
/// only inside JSON strings, so the replace changes no structure.
pub fn encode(message: &Value) -> String {
    message.to_string().replace('/', "\\/")
}

/// Compact JSON with slashes and Unicode as is, as `Response::structured` writes its text.
pub fn compact(value: &Value) -> String {
    value.to_string()
}

/// Pretty JSON with an indent of 4 spaces, as `JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES`.
pub fn pretty(value: &Value) -> String {
    crate::support::json_text::pretty(value).unwrap_or_else(|_| value.to_string())
}

/// The status of an HTTP answer, as `HttpTransport::statusCode`: 202 with no answer, 404 for an
/// unknown method, 500 for an internal error, 400 for another error, else 200.
pub fn http_status(reply: &Reply) -> StatusCode {
    let message = match reply {
        Reply::None => return StatusCode::ACCEPTED,
        Reply::Stream(_) => return StatusCode::OK,
        Reply::One(message) => message,
    };

    match message.get("error") {
        None => StatusCode::OK,
        Some(error) => match error.get("code").and_then(Value::as_i64) {
            Some(METHOD_NOT_FOUND) => StatusCode::NOT_FOUND,
            Some(INTERNAL_ERROR) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        },
    }
}
