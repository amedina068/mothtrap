//! The input of the protocol v1: the `data` object of an `event` item of a
//! batch (`POST /api/ingest/v1/batch`). `docs/ingest-v1.md`, section 13,
//! gives the map to the model.
//!
//! The SDK sends `exceptions` and `frames` newest first. The model keeps
//! them oldest first, so the normalizer reverses each list. `breadcrumbs`
//! are oldest first on the wire and in the model.
//!
//! Three rules of the protocol need a note:
//!
//! - The clock correction (section 5). When `sent_at` of the batch and
//!   `received_at` differ by more than 60 seconds, the event `timestamp` and
//!   each breadcrumb `timestamp` move by the difference. The difference in
//!   whole seconds goes into `contexts.mothtrap.clock_skew_seconds`.
//! - The module rule of JavaScript frames (section 13). A frame of a
//!   `javascript` event with no `module` gets the path of its URL with no
//!   content hash, so a new deploy does not make a new issue.
//! - `contexts.mothtrap` belongs to the server. The server drops the
//!   `mothtrap` context, the `rustybar` context of protocol 1.0 and the
//!   `trace` context of the SDK. The `trace` context comes from the
//!   top-level `trace` object. The events that the server stored before
//!   v0.5.0 keep their `contexts.rustybar`.
//!
//! The normalizer drops each field that the protocol does not define.

use chrono::TimeDelta;
use serde_json::{Map, Value};

use super::{
    NormalizeError, Received, boolean, context_line, context_map, cookies, cut, cut_owned, fingerprint, finish,
    form_encode, free_object, free_value, hex_id, level, map_newest, method, pairs_map, platform, post_context,
    pre_context, request_body, scalar_string, sdk, split_url, string_map, tags, text, unsigned,
};
use crate::client::{self, MAX_USER_AGENT_BYTES};
use crate::limits::{
    KEEP_OLDEST_FRAMES, MAX_BREADCRUMB_CATEGORY_CHARS, MAX_BREADCRUMB_MESSAGE_CHARS, MAX_BREADCRUMB_TYPE_CHARS,
    MAX_BREADCRUMBS, MAX_CONTEXT_VALUE_CHARS, MAX_DIST_CHARS, MAX_ENVIRONMENT_CHARS, MAX_EXCEPTION_TYPE_CHARS,
    MAX_EXCEPTIONS, MAX_FRAMES, MAX_IP_ADDRESS_CHARS, MAX_LOGGER_CHARS, MAX_MECHANISM_TYPE_CHARS, MAX_MESSAGE_CHARS,
    MAX_PATH_CHARS, MAX_RELEASE_CHARS, MAX_SERVER_NAME_CHARS, MAX_SYMBOL_CHARS, MAX_TRANSACTION_CHARS, MAX_URL_CHARS,
    MAX_USER_EMAIL_CHARS, MAX_USER_ID_CHARS,
};
use crate::model::{
    Breadcrumb, Contexts, DebugImage, DebugMeta, Event, Exception, ExceptionList, Frame, FrameNotes, Level, Mechanism,
    Message, Object, Protocol, Request, Sdk, Source, Stacktrace, TraceContext, User,
};
use crate::symbolicate::{self, MAX_DEBUG_IMAGES, SOURCEMAP_IMAGE};
use crate::time::{self, Time, parse_value, to_model};
use crate::values;

/// The SDK name of a batch with no `sdk` object.
pub const UNKNOWN_SDK: &str = "unknown";

/// The largest difference between `sent_at` and `received_at` that changes
/// nothing, in seconds (`docs/ingest-v1.md`, section 5).
pub const CLOCK_TOLERANCE_SECONDS: i64 = 60;

/// The context of the server facts about the event.
pub const SERVER_CONTEXT: &str = "mothtrap";

/// The server fact with the number of values that `values::limit` removed from the event.
pub const VALUES_OMITTED: &str = "values_omitted";

/// The context of the server facts in protocol 1.0. The events that the
/// server stored before v0.5.0 have it.
pub const OLD_SERVER_CONTEXT: &str = "rustybar";

/// The contexts of the SDK that the normalizer drops. The server writes
/// `mothtrap`, and `trace` comes from the top-level `trace` object.
const SERVER_CONTEXTS: [&str; 3] = ["trace", SERVER_CONTEXT, OLD_SERVER_CONTEXT];

/// The fields of the batch that each event of the batch gets. The HTTP
/// handler writes them into the spool record of each event item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Batch {
    /// The `sdk` object of the batch.
    pub sdk: Option<Value>,
    /// The `sent_at` time of the batch, as the SDK sent it. The clock
    /// correction reads it.
    pub sent_at: Option<String>,
}

/// Normalizes the `data` object of one event item into the model. A
/// missing or bad field gets its default, so the result is always a valid
/// event.
///
/// # Errors
///
/// Returns `NormalizeError::NotAnObject` when `data` is not a JSON object.
pub fn normalize(data: &Value, batch: &Batch, received: &Received) -> Result<Event, NormalizeError> {
    let clean = super::without_nul(data);
    let Value::Object(input) = &*clean else {
        return Err(NormalizeError::NotAnObject);
    };
    let get = |key: &str| input.get(key).filter(|value| !value.is_null());
    let skew = clock_skew(batch.sent_at.as_deref(), &received.received_at);
    let timestamp = get("timestamp")
        .and_then(parse_value)
        .and_then(|time| corrected(time, skew))
        .unwrap_or(received.received_at);
    let request_input = get("request");

    let mut server_facts = Object::new();
    if let Some(skew) = skew {
        server_facts.insert("clock_skew_seconds".into(), Value::from(skew.num_seconds()));
    }
    if let Some(omitted) = text(
        request_input.and_then(|r| r.get("body_omitted")),
        MAX_CONTEXT_VALUE_CHARS,
    ) {
        server_facts.insert("request_body_omitted".into(), Value::String(omitted));
    }

    let (tags, tags_omitted) = get("tags").and_then(tags).unzip();
    if let Some(omitted) = tags_omitted.filter(|omitted| *omitted > 0) {
        server_facts.insert("tags_omitted".into(), Value::from(omitted));
    }

    let platform = platform(get("platform"));
    let mut event = Event {
        event_id: received.event_id.clone(),
        timestamp: to_model(&timestamp),
        received_at: to_model(&received.received_at),
        level: level(get("level")).unwrap_or(Level::Error),
        logger: text(get("logger"), MAX_LOGGER_CHARS),
        transaction: text(get("transaction"), MAX_TRANSACTION_CHARS),
        server_name: text(get("server_name"), MAX_SERVER_NAME_CHARS),
        release: text(get("release"), MAX_RELEASE_CHARS),
        dist: text(get("dist"), MAX_DIST_CHARS),
        environment: text(get("environment"), MAX_ENVIRONMENT_CHARS),
        message: get("message").and_then(message),
        exception: get("exceptions").and_then(|value| exceptions(value, &platform)),
        stacktrace: get("stacktrace").and_then(|value| stacktrace(value, &platform)),
        raw_stacktrace: None,
        breadcrumbs: get("breadcrumbs").and_then(|value| breadcrumbs(value, &timestamp, skew)),
        user: get("user").and_then(|value| user(value, received.client_ip.as_deref())),
        request: with_user_agent(request_input.and_then(request), received.user_agent.as_deref()),
        contexts: contexts(get("contexts"), get("trace"), server_facts),
        tags,
        extra: free_object(get("extra")),
        fingerprint: get("fingerprint").and_then(fingerprint),
        sdk: Some(batch_sdk(batch.sdk.as_ref())),
        modules: string_map(get("modules")),
        debug_meta: get("debug_meta").and_then(debug_meta),
        source: Source {
            protocol: Protocol::Rustybar,
            endpoint: received.endpoint,
        },
        platform,
    };
    if event.platform == "javascript" {
        mark_frames_of_scripts(&mut event);
    }
    finish(&mut event);
    let omitted = values::limit(&mut event);
    if omitted > 0 {
        let contexts = event.contexts.get_or_insert_with(|| context_map(&Map::new(), &[]));
        let server_facts = contexts.other.entry(SERVER_CONTEXT.into()).or_default();
        server_facts.insert(VALUES_OMITTED.into(), Value::from(omitted));
    }

    Ok(event)
}

/// `debug_meta` of protocol 1.4: the source maps of the first 100 images. A bad image goes. For a file
/// with two images, the first one stays. The name of a file has no query, because the lookup of a frame
/// does not read it, and a query can have a secret.
fn debug_meta(value: &Value) -> Option<DebugMeta> {
    let sent = value.get("images")?.as_array()?;
    let mut images: Vec<DebugImage> = Vec::new();
    for image in sent.iter().take(MAX_DEBUG_IMAGES).filter_map(debug_image) {
        if images.iter().all(|kept| kept.code_file != image.code_file) {
            images.push(image);
        }
    }
    (!images.is_empty()).then_some(DebugMeta { images })
}

fn debug_image(value: &Value) -> Option<DebugImage> {
    let image = value.as_object()?;
    if image.get("type")?.as_str()? != SOURCEMAP_IMAGE {
        return None;
    }
    let sent = image.get("code_file")?.as_str()?;
    let code_file = symbolicate::without_query(sent);
    if code_file.is_empty() || sent.chars().nth(MAX_PATH_CHARS).is_some() {
        return None;
    }

    Some(DebugImage {
        ty: SOURCEMAP_IMAGE.into(),
        code_file: code_file.to_owned(),
        debug_id: symbolicate::debug_id(image.get("debug_id")?.as_str()?)?,
    })
}

/// The clock correction of `docs/ingest-v1.md`, section 5: `received_at`
/// minus `sent_at`, when the two times differ by more than 60 seconds. A
/// missing or bad `sent_at` gives no correction.
fn clock_skew(sent_at: Option<&str>, received_at: &Time) -> Option<TimeDelta> {
    let sent_at = time::parse_text(sent_at?)?;
    let skew = received_at.signed_duration_since(sent_at);
    (skew.abs() > TimeDelta::seconds(CLOCK_TOLERANCE_SECONDS)).then_some(skew)
}

/// A time of the SDK after the clock correction. A time that the
/// correction moves outside the years 0001 to 9999 is `None`.
fn corrected(time: Time, skew: Option<TimeDelta>) -> Option<Time> {
    match skew {
        Some(skew) => time::shift(&time, skew),
        None => Some(time),
    }
}

/// The SDK of the batch. A batch with no `sdk` object, or with no
/// `sdk.name`, gets `{"name": "unknown"}`.
fn batch_sdk(value: Option<&Value>) -> Sdk {
    let clean = value.map(super::without_nul);
    clean.as_deref().and_then(sdk).unwrap_or_else(|| Sdk {
        name: UNKNOWN_SDK.into(),
        version: None,
        integrations: None,
        packages: None,
    })
}

/// `message`: `formatted` is the text, `template` and `params` are
/// optional. A message with no `formatted` uses its `template`. A string
/// is the formatted text.
fn message(value: &Value) -> Option<Message> {
    match value {
        Value::String(text) if !text.is_empty() => Some(Message {
            formatted: cut(text, MAX_MESSAGE_CHARS),
            message: None,
            params: None,
            for_hash: None,
        }),
        Value::Object(map) => {
            let template = text(map.get("template"), MAX_MESSAGE_CHARS);
            let formatted = text(map.get("formatted"), MAX_MESSAGE_CHARS).or_else(|| template.clone())?;
            let params = match map.get("params") {
                Some(Value::Array(items)) if !items.is_empty() => {
                    Some(items.iter().map(|item| free_value(item, 1)).collect())
                }
                _ => None,
            };
            Some(Message {
                formatted,
                message: template,
                params,
                for_hash: None,
            })
        }
        _ => None,
    }
}

/// `exceptions`, newest first. The model keeps the newest 10, oldest first.
fn exceptions(value: &Value, platform: &str) -> Option<ExceptionList> {
    let mut values: Vec<Exception> = value
        .as_array()?
        .iter()
        .filter_map(|value| exception(value, platform))
        .take(MAX_EXCEPTIONS)
        .collect();
    values.reverse();
    (!values.is_empty()).then_some(ExceptionList { values })
}

fn exception(value: &Value, platform: &str) -> Option<Exception> {
    let map = value.as_object()?;
    let ty = text(map.get("type"), MAX_EXCEPTION_TYPE_CHARS);
    let value = text(map.get("message"), MAX_MESSAGE_CHARS);
    if ty.is_none() && value.is_none() {
        return None;
    }
    Some(Exception {
        ty,
        value,
        type_for_hash: None,
        for_hash: None,
        module: text(map.get("module"), MAX_EXCEPTION_TYPE_CHARS),
        mechanism: map.get("mechanism").and_then(mechanism),
        stacktrace: map.get("frames").and_then(|value| frames(value, platform)),
        raw_stacktrace: None,
    })
}

/// `mechanism`: `type` is required. The model keeps `handled`,
/// `synthetic`, `data`, and the link fields of protocol 1.3: `source`,
/// `exception_id`, `parent_id` and `is_exception_group`. The ids stay as the
/// SDK sent them: positions in the list on the wire.
fn mechanism(value: &Value) -> Option<Mechanism> {
    let map = value.as_object()?;
    Some(Mechanism {
        ty: text(map.get("type"), MAX_MECHANISM_TYPE_CHARS)?,
        handled: boolean(map.get("handled")),
        synthetic: boolean(map.get("synthetic")),
        description: None,
        source: text(map.get("source"), MAX_MECHANISM_TYPE_CHARS),
        exception_id: unsigned(map.get("exception_id")),
        parent_id: unsigned(map.get("parent_id")),
        is_exception_group: boolean(map.get("is_exception_group")),
        data: free_object(map.get("data")),
    })
}

fn stacktrace(value: &Value, platform: &str) -> Option<Stacktrace> {
    frames(value.get("frames")?, platform)
}

/// A list of frames, newest first. The model keeps them oldest first, and
/// at most `MAX_FRAMES`: the oldest 50 and the newest 200. The normalizer
/// maps only the frames that it keeps.
fn frames(value: &Value, platform: &str) -> Option<Stacktrace> {
    let objects: Vec<&Map<String, Value>> = value.as_array()?.iter().rev().filter_map(Value::as_object).collect();
    let count = objects.len();
    let kept: Vec<Frame> = if count <= MAX_FRAMES {
        objects.into_iter().map(|map| frame(map, platform)).collect()
    } else {
        let newest = MAX_FRAMES - KEEP_OLDEST_FRAMES;
        let oldest = objects.iter().take(KEEP_OLDEST_FRAMES);
        oldest
            .chain(objects.iter().skip(count - newest))
            .copied()
            .map(|map| frame(map, platform))
            .collect()
    };
    (!kept.is_empty()).then_some(Stacktrace { frames: kept })
}

/// One frame. A frame with no `in_app` gets the rule of the platform of the
/// event (`docs/event-model.md`, "In-app frames").
fn frame(map: &Map<String, Value>, platform: &str) -> Frame {
    let filename = text(map.get("file"), MAX_PATH_CHARS);
    let abs_path = text(map.get("abs_path"), MAX_PATH_CHARS);
    let module = text(map.get("module"), MAX_SYMBOL_CHARS);
    let function = text(map.get("function"), MAX_SYMBOL_CHARS);
    let context = map.get("context").and_then(Value::as_object);
    // The `in_app` of the SDK is a rule of the app, so it wins.
    let sent = boolean(map.get("in_app"));
    let path = filename.as_deref().or(abs_path.as_deref());
    let library = || path.is_none() && super::rust_go::is_library_module(platform, module.as_deref());
    let default = || super::default_in_app_for(platform, abs_path.as_deref(), filename.as_deref()) && !library();
    let in_app = sent.unwrap_or_else(default);
    let native = path.is_none() && module.is_none();
    let outside_app = sent.is_none()
        && in_app
        && (native || path.is_some_and(|path| super::is_entry_script(platform, path, function.as_deref())));
    Frame {
        module,
        function,
        lineno: unsigned(map.get("line")),
        colno: unsigned(map.get("column")),
        in_app: in_app && !outside_app,
        pre_context: context.and_then(|context| pre_context(context.get("pre"))),
        context_line: context.and_then(|context| context_line(context.get("line"))),
        post_context: context.and_then(|context| post_context(context.get("post"))),
        vars: free_object(map.get("vars")),
        source_map_skipped: false,
        notes: FrameNotes {
            outside_app,
            ..FrameNotes::default()
        },
        filename,
        abs_path,
    }
}

/// `breadcrumbs`, oldest first. The model keeps the newest 100. A
/// breadcrumb with no time gets the time of the event.
fn breadcrumbs(value: &Value, event_time: &Time, skew: Option<TimeDelta>) -> Option<Vec<Breadcrumb>> {
    let crumbs = map_newest(value.as_array()?, MAX_BREADCRUMBS, |item| {
        let map = item.as_object()?;
        let time = map
            .get("timestamp")
            .and_then(parse_value)
            .and_then(|time| corrected(time, skew))
            .unwrap_or(*event_time);
        Some(Breadcrumb {
            timestamp: to_model(&time),
            ty: text(map.get("type"), MAX_BREADCRUMB_TYPE_CHARS).unwrap_or_else(|| "default".into()),
            category: text(map.get("category"), MAX_BREADCRUMB_CATEGORY_CHARS),
            message: text(map.get("message"), MAX_BREADCRUMB_MESSAGE_CHARS),
            level: level(map.get("level")).unwrap_or(Level::Info),
            data: free_object(map.get("data")),
        })
    });
    (!crumbs.is_empty()).then_some(crumbs)
}

/// `user`. A number `id` becomes a string. When `infer_ip` is true and
/// `ip_address` is missing, `ip_address` is the client address of the HTTP
/// request. The model does not keep `infer_ip`.
fn user(value: &Value, client_ip: Option<&str>) -> Option<User> {
    let map = value.as_object()?;
    let infer_ip = boolean(map.get("infer_ip")) == Some(true);
    let ip_address = text(map.get("ip_address"), MAX_IP_ADDRESS_CHARS)
        .or_else(|| client_ip.filter(|_| infer_ip).map(|ip| cut(ip, MAX_IP_ADDRESS_CHARS)));
    let user = User {
        id: text(map.get("id"), MAX_USER_ID_CHARS),
        email: text(map.get("email"), MAX_USER_EMAIL_CHARS),
        username: text(map.get("username"), MAX_USER_ID_CHARS),
        name: text(map.get("name"), MAX_USER_EMAIL_CHARS),
        ip_address,
        data: free_object(map.get("data")),
    };
    let empty = user.id.is_none()
        && user.email.is_none()
        && user.username.is_none()
        && user.name.is_none()
        && user.ip_address.is_none()
        && user.data.is_none();
    (!empty).then_some(user)
}

/// `request`. `body` becomes `data`. A query string in `url` moves to
/// `query_string`, and `query` wins over it. `body_omitted` goes to
/// `contexts.mothtrap`, not here.
fn request(value: &Value) -> Option<Request> {
    let map = value.as_object()?;
    let (url, url_query) = match map.get("url") {
        Some(Value::String(url)) if !url.is_empty() => {
            let (url, query) = split_url(url);
            (Some(cut_owned(url, MAX_URL_CHARS)), query)
        }
        _ => (None, None),
    };
    let request = Request {
        method: method(map.get("method")),
        url,
        query_string: map
            .get("query")
            .and_then(query_string)
            .or_else(|| url_query.map(|query| cut_owned(query, MAX_URL_CHARS))),
        headers: map.get("headers").and_then(pairs_map),
        cookies: map.get("cookies").and_then(cookies),
        env: string_map(map.get("env")),
        data: map.get("body").and_then(request_body),
    };
    let empty = request.method.is_none()
        && request.url.is_none()
        && request.query_string.is_none()
        && request.headers.is_none()
        && request.cookies.is_none()
        && request.env.is_none()
        && request.data.is_none();
    (!empty).then_some(request)
}

/// Adds the `User-Agent` header of the visitor when the event has none. A text over the limit of the
/// parser is not the text of a browser, so the event does not get it.
fn with_user_agent(request: Option<Request>, visitor: Option<&str>) -> Option<Request> {
    let visitor = visitor.filter(|text| !text.is_empty() && text.len() <= MAX_USER_AGENT_BYTES);
    let headers = request.as_ref().and_then(|request| request.headers.as_ref());
    let Some(visitor) = visitor.filter(|_| client::user_agent(headers).is_none()) else {
        return request;
    };
    let mut request = request.unwrap_or(Request {
        method: None,
        url: None,
        query_string: None,
        headers: None,
        cookies: None,
        env: None,
        data: None,
    });
    let headers = request.headers.get_or_insert_default();
    headers.insert("User-Agent".into(), visitor.into());
    Some(request)
}

/// `request.query`. An object gives `key=value` pairs, form-encoded and
/// joined with `&`. A list value gives one pair for each value, for
/// example `items=12&items=15`. A string loses one leading `?`.
fn query_string(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.strip_prefix('?').unwrap_or(text).to_owned(),
        Value::Object(map) => form_encode(map.iter().flat_map(|(key, value)| {
            let values: Vec<String> = match value {
                Value::Array(items) => items.iter().filter_map(scalar_string).collect(),
                other => scalar_string(other).into_iter().collect(),
            };
            values.into_iter().map(move |value| (key.as_str(), value))
        })),
        _ => return None,
    };
    (!text.is_empty()).then(|| cut_owned(text, MAX_URL_CHARS))
}

/// The contexts of the SDK, the `trace` object and the server facts
/// (`contexts.mothtrap`).
fn contexts(value: Option<&Value>, trace: Option<&Value>, server_facts: Object) -> Option<Contexts> {
    let empty = Map::new();
    let map = value.and_then(Value::as_object).unwrap_or(&empty);
    let mut contexts = context_map(map, &SERVER_CONTEXTS);
    contexts.trace = trace.and_then(trace_context);
    if !server_facts.is_empty() {
        contexts.other.insert(SERVER_CONTEXT.into(), server_facts);
    }
    (!super::is_empty(&contexts)).then_some(contexts)
}

/// `trace`: the W3C ids in lowercase. An id with a wrong length or a
/// character that is not hex is dropped.
fn trace_context(value: &Value) -> Option<TraceContext> {
    let map = value.as_object()?;
    let trace = TraceContext {
        trace_id: hex_id(map.get("trace_id"), 32),
        span_id: hex_id(map.get("span_id"), 16),
        parent_span_id: hex_id(map.get("parent_span_id"), 16),
        op: None,
        status: None,
        data: None,
        other: Map::new(),
    };
    let empty = trace.trace_id.is_none() && trace.span_id.is_none() && trace.parent_span_id.is_none();
    (!empty).then_some(trace)
}

/// Gives each frame of a `javascript` event with no `module` the module of
/// its URL (`abs_path`, else `filename`), and marks the frames of inline scripts.
fn mark_frames_of_scripts(event: &mut Event) {
    let page = event.request.as_ref().and_then(|request| request.url.as_deref());
    let chains = event
        .exception
        .iter_mut()
        .flat_map(|list| list.values.iter_mut())
        .filter_map(|exception| exception.stacktrace.as_mut());
    let frames = chains
        .chain(event.stacktrace.as_mut())
        .flat_map(|stacktrace| stacktrace.frames.iter_mut());
    for frame in frames {
        let (abs_path, file) = (frame.abs_path.as_deref(), frame.filename.as_deref());
        frame.notes.inline_script = is_inline_script(page, abs_path, file, frame.module.as_deref());
        if frame.module.is_none() {
            frame.module = abs_path.or(file).and_then(javascript_module);
        }
    }
}

/// The extensions of a script file at a URL, also of the files that a dev server sends.
const SCRIPT_FILES: [&str; 12] = [
    "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte", "astro", "wasm",
];

/// The first folders of the scripts of the Vite dev server, which can have no extension.
const VITE_FOLDERS: [&str; 4] = ["@vite", "@react-refresh", "@id", "@fs"];

/// True for a frame of an inline `<script>` or of an attribute such as `onclick`. A browser gives such
/// a frame the URL of the page. `page` is the URL of the page of the event. The other values are the
/// strings of the frame.
///
/// If two strings of the frame are not from the same URL, the frame is not of an inline script. This rule
/// only marks a frame. `grouping::version_2` examines the text of the hash before the mark has an effect.
///
/// A router can change the URL of the page with no load, and the frame keeps the first URL. So the rule
/// compares the origins and not the URLs. A URL of the origin of the page is a page when it has no
/// extension of a script. A URL of another origin is always a script, because a page cannot run the
/// inline scripts of another origin.
///
/// The rule cannot see a script with no extension on the origin of the page. The grouping thus always
/// reads the message of an inline script.
pub fn is_inline_script(page: Option<&str>, abs_path: Option<&str>, file: Option<&str>, module: Option<&str>) -> bool {
    let Some(url) = abs_path.or(file) else {
        return false;
    };
    if file.is_some_and(|file| file != url) {
        return false;
    }
    let Some((origin, path)) = web_origin(url) else {
        return false;
    };
    if page.and_then(web_origin).is_none_or(|(page, _)| page != origin) {
        return false;
    }
    let of_the_url = javascript_module(url);
    // The SDK or a source map knows the module.
    if module.is_some_and(|module| of_the_url.as_deref() != Some(module)) {
        return false;
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let first = path.trim_start_matches('/').split('/').next().unwrap_or_default();
    // The source map step reads the extension from the whole URL, so `https://app.js` is a script here too.
    let whole = url.split(['?', '#']).next().unwrap_or(url);
    !VITE_FOLDERS.contains(&first) && !names_a_script(whole) && of_the_url.is_none_or(|module| !names_a_script(&module))
}

/// True when the last part of a path or of a URL has the extension of a script, in upper case or in lower
/// case. A path that the ingest cut has no end, so it can be the path of a script too.
pub(crate) fn names_a_script(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    // Firefox writes `cart.js line 3 > eval` for the code of an `eval`.
    let extension = file
        .rsplit_once('.')
        .and_then(|(_, end)| end.split(|c: char| !c.is_ascii_alphanumeric()).next());
    path.ends_with(super::CUT_MARK)
        || extension.is_some_and(|extension| SCRIPT_FILES.iter().any(|file| file.eq_ignore_ascii_case(extension)))
}

/// The origin of a URL, for example `https://shop.example.com`, and the text after it. `None` for a URL
/// with no host.
fn web_origin(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if host == 0 || !is_scheme(scheme) {
        return None;
    }
    url.split_at_checked(scheme.len() + "://".len() + host)
}

/// The module of a JavaScript file: the path of the URL with no origin, no
/// query and no fragment, and with no content hash in the file name.
/// `https://shop.example.com/build/assets/app-3f9c2a1b.js` becomes
/// `build/assets/app.js`.
pub fn javascript_module(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let path = match path.split_once("://") {
        Some((scheme, rest)) if is_scheme(scheme) => rest.find('/').map_or("", |slash| &rest[slash..]),
        _ => path,
    };
    let path = path.trim_start_matches('/');
    let (folder, file) = match path.rsplit_once('/') {
        Some((folder, file)) => (Some(folder), file),
        None => (None, path),
    };
    if file.is_empty() {
        return None;
    }
    let (stem, extension) = match file.rfind('.') {
        Some(dot) if dot > 0 => file.split_at(dot),
        _ => (file, ""),
    };
    let stem = without_content_hash(stem);
    let module = match folder {
        Some(folder) => format!("{folder}/{stem}{extension}"),
        None => format!("{stem}{extension}"),
    };
    Some(cut_owned(module, MAX_SYMBOL_CHARS))
}

/// True when the text is a URL scheme, for example `https` or `app`.
fn is_scheme(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The length of a content hash of Rollup (Vite) and esbuild.
const SHORT_HASH_LENGTH: usize = 8;

/// The file name with no content hash at its end. A content hash follows a
/// `-` or a `.`, and it is one of these:
///
/// - 8 to 32 lowercase hex characters with at least one digit, as webpack
///   and the older Vite versions make.
/// - 8 characters of `A-Z`, `a-z`, `0-9`, `_` and `-` with at least one digit
///   or one uppercase letter, as Rollup (Vite) and esbuild make.
///
/// The second rule reads the last 8 characters, because a Rollup hash can
/// contain a `-`. A word such as `polyfill` is not a hash.
fn without_content_hash(stem: &str) -> &str {
    let is_separator = |index: usize| stem.as_bytes().get(index).is_some_and(|b| matches!(b, b'-' | b'.'));
    let hash_after = |index: usize| stem.get(index + 1..).unwrap_or_default();
    let name_before = |index: usize| stem.get(..index).unwrap_or(stem);

    if let Some(separator) = stem.rfind(['-', '.']) {
        let hash = hash_after(separator);
        let hex = (SHORT_HASH_LENGTH..=32).contains(&hash.len())
            && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && hash.bytes().any(|b| b.is_ascii_digit());
        if separator > 0 && hex {
            return name_before(separator);
        }
    }
    let Some(separator) = stem.len().checked_sub(SHORT_HASH_LENGTH + 1) else {
        return stem;
    };
    if separator == 0 || !is_separator(separator) {
        return stem;
    }
    let hash = hash_after(separator);
    let short = hash
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && hash.bytes().any(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    if short { name_before(separator) } else { stem }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::MAX_TAGS;
    use crate::model::Endpoint;
    use serde_json::json;

    fn received() -> Received {
        Received {
            event_id: "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e".into(),
            received_at: time::parse_text("2026-12-16T10:00:01Z").unwrap(),
            client_ip: Some("203.0.113.9".into()),
            user_agent: None,
            endpoint: Endpoint::Batch,
        }
    }

    fn batch() -> Batch {
        Batch {
            sdk: Some(json!({"name": "mothtrap.php", "version": "1.0.0"})),
            sent_at: Some("2026-12-16T10:00:00.250Z".into()),
        }
    }

    #[test]
    fn the_smallest_batch_gets_the_defaults() {
        let data = json!({"level": "error", "message": {"formatted": "Hello from curl"}});
        let event = normalize(&data, &Batch::default(), &received()).unwrap();

        assert_eq!(event.event_id, "0f8a3c1e-6b2d-4f7a-9c1e-2d3b4a5c6d7e");
        assert_eq!(event.timestamp, "2026-12-16T10:00:01.000000Z");
        assert_eq!(event.platform, "other");
        assert_eq!(event.level, Level::Error);
        assert_eq!(event.message.unwrap().formatted, "Hello from curl");
        assert_eq!(event.sdk.unwrap().name, UNKNOWN_SDK);
        assert_eq!(event.source.protocol, Protocol::Rustybar);
        assert_eq!(event.source.endpoint, Endpoint::Batch);
    }

    #[test]
    fn the_first_fields_map_to_the_model() {
        let data = json!({
            "timestamp": "2026-12-16T11:00:00+01:00",
            "level": "LOUD",
            "platform": "PHP",
            "release": "shop@2.4.0",
            "environment": "production",
            "message": {"formatted": "Order 7 failed", "template": "Order {order} failed", "params": [7]},
        });
        let event = normalize(&data, &batch(), &received()).unwrap();

        assert_eq!(event.timestamp, "2026-12-16T10:00:00.000000Z");
        assert_eq!(event.level, Level::Error);
        assert_eq!(event.platform, "php");
        assert_eq!(event.release.as_deref(), Some("shop@2.4.0"));
        assert_eq!(event.environment.as_deref(), Some("production"));
        let message = event.message.unwrap();
        assert_eq!(message.formatted, "Order 7 failed");
        assert_eq!(message.message.as_deref(), Some("Order {order} failed"));
        assert_eq!(message.params, Some(vec![json!(7)]));
        let sdk = event.sdk.unwrap();
        assert_eq!(
            (sdk.name.as_str(), sdk.version.as_deref()),
            ("mothtrap.php", Some("1.0.0"))
        );
    }

    #[test]
    fn exceptions_and_frames_are_reversed() {
        let data = json!({
            "exceptions": [
                {
                    "type": "RuntimeException",
                    "message": "Card declined",
                    "mechanism": {"type": "laravel.exception_handler", "handled": false, "description": "dropped"},
                    "frames": [
                        {"function": "charge", "file": "app/Payments.php", "line": 44, "column": 9,
                         "context": {"pre": ["a"], "line": "throw", "post": ["b"]}},
                        {"function": "dispatch", "abs_path": "/srv/shop/vendor/laravel/Router.php", "line": 46}
                    ]
                },
                {"type": "GuzzleException", "message": "402"}
            ]
        });
        let event = normalize(&data, &batch(), &received()).unwrap();
        let values = event.exception.unwrap().values;

        assert_eq!(values[0].ty.as_deref(), Some("GuzzleException"));
        assert_eq!(values[1].ty.as_deref(), Some("RuntimeException"));
        assert_eq!(values[1].value.as_deref(), Some("Card declined"));
        let mechanism = values[1].mechanism.as_ref().unwrap();
        assert_eq!(mechanism.ty, "laravel.exception_handler");
        assert_eq!(mechanism.handled, Some(false));
        assert_eq!(mechanism.description, None);
        let frames = &values[1].stacktrace.as_ref().unwrap().frames;
        assert_eq!(frames[0].function.as_deref(), Some("dispatch"));
        assert!(!frames[0].in_app);
        assert_eq!(frames[1].function.as_deref(), Some("charge"));
        assert_eq!(frames[1].filename.as_deref(), Some("app/Payments.php"));
        assert_eq!((frames[1].lineno, frames[1].colno), (Some(44), Some(9)));
        assert!(frames[1].in_app);
        assert_eq!(frames[1].context_line.as_deref(), Some("throw"));
        assert_eq!(frames[1].pre_context, Some(vec!["a".to_owned()]));
        assert_eq!(frames[1].post_context, Some(vec!["b".to_owned()]));
    }

    #[test]
    fn the_link_fields_of_protocol_1_3_map_to_the_mechanism() {
        let data = json!({
            "exceptions": [
                {"type": "ExceptionGroup", "message": "checkout failed (2 sub-exceptions)",
                 "mechanism": {"type": "excepthook", "handled": false, "exception_id": 0, "is_exception_group": true}},
                {"type": "ValueError", "message": "bad card",
                 "mechanism": {"type": "chained", "source": "exceptions[0]", "exception_id": 1, "parent_id": 0}},
                {"type": "TimeoutError", "message": "bank timeout",
                 "mechanism": {"type": "chained", "source": "exceptions[1]", "exception_id": 2, "parent_id": 0}},
                {"type": "ConnectionError", "message": "bank down",
                 "mechanism": {"type": "chained", "source": "__cause__", "exception_id": 3, "parent_id": 0}}
            ]
        });
        let event = normalize(&data, &batch(), &received()).unwrap();
        let values = event.exception.unwrap().values;
        let mechanisms: Vec<&Mechanism> = values.iter().map(|value| value.mechanism.as_ref().unwrap()).collect();

        let group = mechanisms[3];
        assert_eq!(values[3].ty.as_deref(), Some("ExceptionGroup"));
        assert_eq!(
            (
                group.exception_id,
                group.parent_id,
                group.is_exception_group,
                group.source.as_deref()
            ),
            (Some(0), None, Some(true), None)
        );
        let cause = mechanisms[0];
        assert_eq!(values[0].ty.as_deref(), Some("ConnectionError"));
        assert_eq!(
            (
                cause.exception_id,
                cause.parent_id,
                cause.is_exception_group,
                cause.source.as_deref()
            ),
            (Some(3), Some(0), None, Some("__cause__"))
        );
        assert_eq!(mechanisms[2].source.as_deref(), Some("exceptions[0]"));
        assert_eq!(mechanisms[1].source.as_deref(), Some("exceptions[1]"));
    }

    #[test]
    fn a_chain_with_no_ids_keeps_no_ids() {
        let data = json!({
            "exceptions": [
                {"type": "RuntimeException", "mechanism": {"type": "generic"}},
                {"type": "PDOException", "mechanism": {"type": "chained", "source": "s".repeat(200), "is_exception_group": "yes"}}
            ]
        });
        let event = normalize(&data, &batch(), &received()).unwrap();
        let values = event.exception.unwrap().values;

        let newest = values[1].mechanism.as_ref().unwrap();
        assert_eq!(
            (newest.exception_id, newest.parent_id, newest.source.as_ref()),
            (None, None, None)
        );
        let cause = values[0].mechanism.as_ref().unwrap();
        assert_eq!((cause.exception_id, cause.parent_id), (None, None));
        assert_eq!(cause.is_exception_group, None);
        assert_eq!(
            cause.source.as_ref().map(|source| source.chars().count()),
            Some(MAX_MECHANISM_TYPE_CHARS)
        );
    }

    #[test]
    fn the_newest_10_exceptions_and_the_kept_frames() {
        let exceptions: Vec<Value> = (0..12).map(|n| json!({"type": format!("E{n}")})).collect();
        let frames: Vec<Value> = (0..300).map(|n| json!({"line": n + 1})).collect();
        let data = json!({"exceptions": exceptions, "stacktrace": {"frames": frames}});
        let event = normalize(&data, &batch(), &received()).unwrap();

        let values = event.exception.unwrap().values;
        assert_eq!(values.len(), 10);
        assert_eq!(values[0].ty.as_deref(), Some("E9"));
        assert_eq!(values[9].ty.as_deref(), Some("E0"));
        let frames = event.stacktrace.unwrap().frames;
        assert_eq!(frames.len(), MAX_FRAMES);
        // The wire order is newest first: line 300 is the oldest frame.
        assert_eq!(frames[0].lineno, Some(300));
        assert_eq!(frames[49].lineno, Some(251));
        assert_eq!(frames[50].lineno, Some(200));
        assert_eq!(frames[249].lineno, Some(1));
    }

    #[test]
    fn a_long_function_name_is_cut_to_the_model_limit() {
        let name = "f".repeat(1024);
        let data = json!({"stacktrace": {"frames": [{"function": name}]}});
        let event = normalize(&data, &batch(), &received()).unwrap();
        let function = event.stacktrace.unwrap().frames[0].function.clone().unwrap();

        assert_eq!(function.chars().count(), MAX_SYMBOL_CHARS);
        assert!(function.ends_with("..."));
    }

    #[test]
    fn an_event_with_no_message_and_no_exception_is_unlabeled() {
        let event = normalize(&json!({}), &batch(), &received()).unwrap();
        assert_eq!(event.message.unwrap().formatted, super::super::UNLABELED);
    }

    #[test]
    fn data_that_is_not_an_object_is_refused() {
        assert_eq!(
            normalize(&json!([1]), &batch(), &received()),
            Err(NormalizeError::NotAnObject)
        );
    }

    #[test]
    fn nul_is_removed() {
        let data: Value =
            serde_json::from_str(r#"{"message": {"formatted": "a\u0000b"}, "tags": {"k\u0000": "v\u0000"}}"#).unwrap();
        let batch = Batch {
            sdk: Some(serde_json::from_str(r#"{"name": "rustybar\u0000.php"}"#).unwrap()),
            sent_at: None,
        };
        let event = normalize(&data, &batch, &received()).unwrap();
        let text = serde_json::to_string(&event).unwrap();

        assert!(!text.contains("\\u0000"), "{text}");
        assert_eq!(event.sdk.unwrap().name, "rustybar.php");
    }

    fn received_from(client_ip: Option<&str>) -> Received {
        Received {
            client_ip: client_ip.map(str::to_owned),
            user_agent: None,
            ..received()
        }
    }

    fn sent_at(text: &str) -> Batch {
        Batch {
            sent_at: Some(text.into()),
            ..batch()
        }
    }

    fn server_context(event: &Event) -> Option<&Object> {
        event.contexts.as_ref()?.other.get(SERVER_CONTEXT)
    }

    #[test]
    fn a_skew_of_more_than_60_seconds_moves_each_time() {
        let data = json!({
            "timestamp": "2026-12-16T09:57:59.870Z",
            "breadcrumbs": [{"timestamp": "2026-12-16T09:57:41.120Z"}, {"message": "no time"}],
        });
        // received_at is 10:00:01. The client clock is 120.6 seconds behind.
        let event = normalize(&data, &sent_at("2026-12-16T09:58:00.400Z"), &received()).unwrap();

        assert_eq!(event.timestamp, "2026-12-16T10:00:00.470000Z");
        let crumbs = event.breadcrumbs.as_ref().unwrap();
        assert_eq!(crumbs[0].timestamp, "2026-12-16T09:59:41.720000Z");
        // A breadcrumb with no time gets the corrected time of the event.
        assert_eq!(crumbs[1].timestamp, event.timestamp);
        // The skew is an integer in whole seconds, with the fraction dropped.
        assert_eq!(
            server_context(&event),
            Some(&json!({"clock_skew_seconds": 120}).as_object().unwrap().clone())
        );
    }

    #[test]
    fn a_client_clock_that_is_ahead_gives_a_negative_skew() {
        let data = json!({"timestamp": "2026-12-16T10:05:00.900Z"});
        let event = normalize(&data, &sent_at("2026-12-16T10:05:01.900Z"), &received()).unwrap();

        assert_eq!(event.timestamp, "2026-12-16T10:00:00.000000Z");
        assert_eq!(server_context(&event).unwrap()["clock_skew_seconds"], -300);
    }

    #[test]
    fn a_skew_of_60_seconds_or_less_changes_nothing() {
        let data =
            json!({"timestamp": "2026-12-16T09:59:00.000Z", "breadcrumbs": [{"timestamp": "2026-12-16T09:58:00Z"}]});
        for sent in ["2026-12-16T09:59:01Z", "2026-12-16T10:01:01Z", "not a time"] {
            let event = normalize(&data, &sent_at(sent), &received()).unwrap();
            assert_eq!(event.timestamp, "2026-12-16T09:59:00.000000Z", "{sent}");
            assert_eq!(event.breadcrumbs.unwrap()[0].timestamp, "2026-12-16T09:58:00.000000Z");
            assert!(event.contexts.is_none(), "{sent}");
        }
        let event = normalize(&data, &Batch::default(), &received()).unwrap();
        assert_eq!(event.timestamp, "2026-12-16T09:59:00.000000Z");
    }

    #[test]
    fn the_correction_does_not_move_the_received_time() {
        // An event with no timestamp gets received_at, which needs no correction.
        let event = normalize(&json!({}), &sent_at("2026-12-16T09:00:00Z"), &received()).unwrap();
        assert_eq!(event.timestamp, "2026-12-16T10:00:01.000000Z");
        assert_eq!(server_context(&event).unwrap()["clock_skew_seconds"], 3601);
    }

    #[test]
    fn a_corrected_time_out_of_range_becomes_the_received_time() {
        let data = json!({"timestamp": "9999-12-31T23:59:00Z", "breadcrumbs": [{"timestamp": "9999-12-31T23:59:00Z"}]});
        let event = normalize(&data, &sent_at("0001-01-01T00:00:00Z"), &received()).unwrap();
        assert_eq!(event.timestamp, "2026-12-16T10:00:01.000000Z");
        assert_eq!(event.breadcrumbs.unwrap()[0].timestamp, event.timestamp);
    }

    #[test]
    fn the_sdk_cannot_write_the_server_contexts() {
        let data = json!({
            "contexts": {
                "mothtrap": {"clock_skew_seconds": 9999},
                "rustybar": {"clock_skew_seconds": 9999},
                "trace": {"trace_id": "4bf92f3577b34da6a3ce929d0e0e4736"},
                "os": {"name": "Linux", "kernel_version": "6.12"},
                "device": {"family": "Desktop", "arch": "x86_64"},
                "job": {"name": "App\\Jobs\\SendInvoice", "attempts": 3},
                "not_an_object": 7,
            },
        });
        let event = normalize(&data, &batch(), &received()).unwrap();
        let contexts = event.contexts.unwrap();

        assert!(contexts.trace.is_none());
        assert!(!contexts.other.contains_key(SERVER_CONTEXT));
        assert!(!contexts.other.contains_key(OLD_SERVER_CONTEXT));
        assert!(!contexts.other.contains_key("not_an_object"));
        let os = contexts.os.unwrap();
        assert_eq!(os.name.as_deref(), Some("Linux"));
        assert_eq!(os.other["kernel_version"], "6.12");
        assert_eq!(contexts.device.unwrap().arch.as_deref(), Some("x86_64"));
        assert_eq!(contexts.other["job"]["attempts"], 3);
    }

    #[test]
    fn the_trace_object_becomes_the_trace_context() {
        let data = json!({"trace": {
            "trace_id": "4BF92F3577B34DA6A3CE929D0E0E4736",
            "span_id": "00f067aa0ba902b7",
            "parent_span_id": "short",
            "sampled": true,
        }});
        let event = normalize(&data, &batch(), &received()).unwrap();
        let trace = event.contexts.unwrap().trace.unwrap();

        assert_eq!(trace.trace_id.as_deref(), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
        assert_eq!(trace.span_id.as_deref(), Some("00f067aa0ba902b7"));
        assert!(trace.parent_span_id.is_none());
        assert!(trace.other.is_empty());
        let bad = normalize(&json!({"trace": {"trace_id": "xyz"}}), &batch(), &received()).unwrap();
        assert!(bad.contexts.is_none());
    }

    #[test]
    fn infer_ip_fills_only_a_missing_ip_address() {
        let infer = json!({"user": {"id": 42, "infer_ip": true}});
        let user = normalize(&infer, &batch(), &received()).unwrap().user.unwrap();
        assert_eq!(user.id.as_deref(), Some("42"));
        assert_eq!(user.ip_address.as_deref(), Some("203.0.113.9"));

        let given = json!({"user": {"ip_address": "192.0.2.1", "infer_ip": true}});
        let user = normalize(&given, &batch(), &received()).unwrap().user.unwrap();
        assert_eq!(user.ip_address.as_deref(), Some("192.0.2.1"));

        for data in [
            json!({"user": {"id": "7"}}),
            json!({"user": {"id": "7", "infer_ip": false}}),
        ] {
            let user = normalize(&data, &batch(), &received()).unwrap().user.unwrap();
            assert!(user.ip_address.is_none(), "{data}");
        }
        let no_client = normalize(&infer, &batch(), &received_from(None)).unwrap().user.unwrap();
        assert!(no_client.ip_address.is_none());
        // `infer_ip` alone is not a user.
        let alone = json!({"user": {"infer_ip": true}});
        assert!(
            normalize(&alone, &batch(), &received_from(None))
                .unwrap()
                .user
                .is_none()
        );
    }

    #[test]
    fn the_user_agent_of_the_visitor_fills_only_a_missing_header() {
        let visitor = |data: Value, user_agent: &str| {
            let received = Received {
                user_agent: Some(user_agent.into()),
                ..received()
            };
            normalize(&data, &batch(), &received).unwrap()
        };
        let headers = |event: Event| serde_json::to_value(event.request.and_then(|request| request.headers)).unwrap();

        let none = visitor(json!({}), "curl/8.5.0");
        assert_eq!(headers(none), json!({"User-Agent": "curl/8.5.0"}));
        let other = json!({"request": {"url": "https://a.test/", "headers": {"Accept": "*/*"}}});
        let other = visitor(other, "curl/8.5.0");
        assert_eq!(other.request.as_ref().unwrap().url.as_deref(), Some("https://a.test/"));
        assert_eq!(headers(other), json!({"Accept": "*/*", "User-Agent": "curl/8.5.0"}));
        let sent = json!({"request": {"headers": {"user-agent": "sent"}}});
        assert_eq!(headers(visitor(sent, "curl/8.5.0")), json!({"user-agent": "sent"}));

        // The user agent never adds an address, and a text over the limit adds nothing.
        assert!(visitor(json!({}), "curl/8.5.0").user.is_none());
        for bad in [String::new(), "a".repeat(MAX_USER_AGENT_BYTES + 1)] {
            assert!(visitor(json!({}), &bad).request.is_none());
        }
        assert!(normalize(&json!({}), &batch(), &received()).unwrap().request.is_none());
    }

    #[test]
    fn the_user_keeps_only_the_fields_of_the_protocol() {
        let data = json!({"user": {
            "id": "7", "email": "ana@example.com", "username": "ana", "name": "Ana",
            "data": {"plan": "pro"}, "segment": "dropped",
        }});
        let user = normalize(&data, &batch(), &received()).unwrap().user.unwrap();

        assert_eq!(user.email.as_deref(), Some("ana@example.com"));
        assert_eq!(user.username.as_deref(), Some("ana"));
        assert_eq!(user.name.as_deref(), Some("Ana"));
        assert_eq!(Value::Object(user.data.unwrap()), json!({"plan": "pro"}));
    }

    #[test]
    fn a_query_list_gives_one_pair_for_each_value() {
        let data = json!({"request": {
            "method": "post",
            "url": "https://shop.example.com/checkout?ignored=1#top",
            "query": {"step": "pay", "items": ["12", 15], "q": "a b", "skip": {"a": 1}},
            "body": {"order": 77},
            "body_omitted": "too_large",
            "env": {"REMOTE_ADDR": "10.0.0.1"},
            "cookies": {"theme": "dark"},
        }});
        let event = normalize(&data, &batch(), &received()).unwrap();
        let request = event.request.as_ref().unwrap();

        assert_eq!(request.method.as_deref(), Some("POST"));
        assert_eq!(request.url.as_deref(), Some("https://shop.example.com/checkout"));
        assert_eq!(
            request.query_string.as_deref(),
            Some("step=pay&items=12&items=15&q=a+b")
        );
        assert_eq!(request.data, Some(json!({"order": 77})));
        assert_eq!(request.env.as_ref().unwrap()["REMOTE_ADDR"], "10.0.0.1");
        assert_eq!(request.cookies.as_ref().unwrap()["theme"], "dark");
        assert_eq!(server_context(&event).unwrap()["request_body_omitted"], "too_large");
    }

    #[test]
    fn an_event_keeps_its_first_200_tags_and_says_how_many_it_does_not_have() {
        let names = |event: &Event| -> Vec<String> { event.tags.as_ref().unwrap().keys().cloned().collect() };
        let omitted = |event: &Event| server_context(event).and_then(|facts| facts.get("tags_omitted").cloned());
        let mut tags = Object::new();
        for n in 0..MAX_TAGS {
            // The order of the SDK is not the order of the alphabet.
            tags.insert(format!("t{}", MAX_TAGS - n), json!("v"));
        }

        let full = normalize(&json!({ "tags": tags }), &batch(), &received()).unwrap();
        assert_eq!(names(&full).len(), MAX_TAGS);
        assert_eq!(omitted(&full), None);

        // The tags that the server reads stay, also at the end.
        for key in ["more", "environment", "release", "browser", "os", "device"] {
            tags.insert(key.into(), json!("last"));
        }
        let pairs: Vec<Value> = tags.iter().map(|(key, value)| json!([key, value])).collect();
        for tags in [json!(tags), json!(pairs)] {
            let event = normalize(&json!({ "tags": tags }), &batch(), &received()).unwrap();
            let kept = event.tags.as_ref().unwrap();

            assert_eq!(kept.len(), MAX_TAGS);
            assert_eq!(omitted(&event), Some(json!(6)));
            for key in ["environment", "release", "browser", "os", "device"] {
                assert_eq!(kept.get(key).map(String::as_str), Some("last"), "{key}");
            }
            assert!(kept.contains_key("t200") && kept.contains_key("t6"));
            for key in ["t5", "t1", "more"] {
                assert!(!kept.contains_key(key), "{key}");
            }
        }
    }

    #[test]
    fn a_tag_that_comes_two_times_counts_one_time() {
        let mut pairs: Vec<Value> = (0..MAX_TAGS).map(|n| json!([format!("t{n}"), "a"])).collect();
        pairs.extend([json!(["t0", "b"]), json!(["more", "a"]), json!(["more", "b"])]);
        let event = normalize(&json!({ "tags": pairs }), &batch(), &received()).unwrap();

        assert_eq!(event.tags.as_ref().unwrap()["t0"], "b");
        assert_eq!(server_context(&event).unwrap()["tags_omitted"], 1);
    }

    #[test]
    fn a_string_query_loses_its_leading_question_mark() {
        for (query, expected) in [
            ("?tab=payment", Some("tab=payment")),
            ("a=1&a=2", Some("a=1&a=2")),
            ("?", None),
        ] {
            let data = json!({"request": {"url": "https://shop.example.com/cart", "query": query}});
            let request = normalize(&data, &batch(), &received()).unwrap().request.unwrap();
            assert_eq!(request.query_string.as_deref(), expected, "{query}");
        }
        let in_url = json!({"request": {"url": "https://shop.example.com/cart?tab=payment"}});
        let request = normalize(&in_url, &batch(), &received()).unwrap().request.unwrap();
        assert_eq!(request.query_string.as_deref(), Some("tab=payment"));
    }

    #[test]
    fn breadcrumbs_get_the_default_type_and_level() {
        let crumbs: Vec<Value> = (0..105)
            .map(|n| json!({"timestamp": "2026-12-16T09:59:00Z", "message": format!("m{n}")}))
            .collect();
        let event = normalize(&json!({"breadcrumbs": crumbs}), &batch(), &received()).unwrap();
        let crumbs = event.breadcrumbs.unwrap();

        assert_eq!(crumbs.len(), MAX_BREADCRUMBS);
        assert_eq!(crumbs[0].message.as_deref(), Some("m5"));
        assert_eq!(crumbs[0].ty, "default");
        assert_eq!(crumbs[0].level, Level::Info);
    }

    #[test]
    fn javascript_frames_get_a_module_with_no_hash() {
        let cases = [
            (
                "https://shop.example.com/build/assets/app-3f9c2a1b.js",
                Some("build/assets/app.js"),
            ),
            (
                "https://shop.example.com/assets/index-BmK3xQ9_.js?v=2#x",
                Some("assets/index.js"),
            ),
            (
                "https://shop.example.com/assets/Show-B-c1Xy_9.mjs",
                Some("assets/Show.mjs"),
            ),
            ("https://cdn.example.com/main.3f9c2a1b5e6d7f8a9b0c.js", Some("main.js")),
            ("https://cdn.example.com/chunk-ABCD1234.js", Some("chunk.js")),
            (
                "https://shop.example.com/js/app-polyfill.js",
                Some("js/app-polyfill.js"),
            ),
            (
                "https://shop.example.com/js/jquery-3.7.1.min.js",
                Some("js/jquery-3.7.1.min.js"),
            ),
            ("app:///src/main.js", Some("src/main.js")),
            ("/build/assets/app-3f9c2a1b.js", Some("build/assets/app.js")),
            ("https://shop.example.com/", None),
        ];
        for (url, expected) in cases {
            assert_eq!(javascript_module(url).as_deref(), expected, "{url}");
        }
    }

    #[test]
    fn a_python_frame_in_a_library_path_is_not_in_app() {
        let frames = json!([
            {"function": "decode", "abs_path": "/home/ana/.pyenv/versions/3.12.4/lib/python3.12/json/decoder.py"},
            {"function": "run", "abs_path": r"C:\Users\ana\AppData\Local\Programs\Python\Python312\Lib\runpy.py"},
            {"function": "_call_with_frames_removed", "abs_path": "<frozen importlib._bootstrap>"},
            {"function": "load", "abs_path": "/opt/conda/lib/python3.11/json/__init__.py", "in_app": true},
            {"function": "refund", "abs_path": "/srv/app/shop/refunds.py"},
        ]);
        let data = |platform: &str| json!({"platform": platform, "exceptions": [{"type": "E", "frames": frames}], "stacktrace": {"frames": frames}});
        let in_app = |stack: &Stacktrace| stack.frames.iter().map(|frame| frame.in_app).collect::<Vec<bool>>();

        let event = normalize(&data("python"), &batch(), &received()).unwrap();
        // Oldest first. An explicit `in_app` stays.
        assert_eq!(
            in_app(event.exception.unwrap().values[0].stacktrace.as_ref().unwrap()),
            [true, true, false, false, false]
        );
        assert_eq!(in_app(&event.stacktrace.unwrap()), [true, true, false, false, false]);

        // The Python paths do not change the frames of another platform.
        let node = normalize(&data("node"), &batch(), &received()).unwrap();
        assert_eq!(in_app(&node.stacktrace.unwrap()), [true, true, false, true, true]);
    }

    #[test]
    fn the_module_rule_applies_only_to_javascript_frames_with_no_module() {
        let frames = json!([
            {"function": "a", "abs_path": "https://shop.example.com/assets/app-3f9c2a1b.js"},
            {"function": "b", "file": "https://shop.example.com/assets/app-3f9c2a1b.js", "module": "given"},
            {"function": "c"},
        ]);
        let data = |platform: &str| json!({"platform": platform, "exceptions": [{"type": "E", "frames": frames}], "stacktrace": {"frames": frames}});

        let event = normalize(&data("javascript"), &batch(), &received()).unwrap();
        for stack in [
            &event.exception.unwrap().values[0].stacktrace.clone().unwrap(),
            &event.stacktrace.unwrap(),
        ] {
            let modules: Vec<Option<&str>> = stack.frames.iter().map(|frame| frame.module.as_deref()).collect();
            assert_eq!(modules, [None, Some("given"), Some("assets/app.js")]);
        }
        let node = normalize(&data("node"), &batch(), &received())
            .unwrap()
            .stacktrace
            .unwrap();
        let modules: Vec<Option<&str>> = node.frames.iter().map(|frame| frame.module.as_deref()).collect();
        assert_eq!(modules, [None, Some("given"), None]);
    }
}
